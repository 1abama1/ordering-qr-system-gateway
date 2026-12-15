#include <ArduinoJson.h>
#include "HardwareAdapter.h"
#ifdef __AVR__
#include <avr/wdt.h>
#endif

constexpr size_t MAX_FRAME=256;
char input[MAX_FRAME+1];
char output[MAX_FRAME+1];
char helloNonce[33]="";
size_t inputSize=0, outputSize=0, outputOffset=0;
bool discarding=false, handshaken=false, moving=false, movingNotice=false;
uint32_t sequence=0, lastHost=0, moveStarted=0;
uint16_t durationMs=0, elapsedMs=0;
uint8_t activePwm=0;
bool activeTest=false;
bool home=false, doneNotice=false, statusPending=false;
uint8_t target=0;
char commandId[37]="";
// Bounded extra replay guard. Gateway SQLite is authoritative across resets.
uint32_t recent[8]={};
uint8_t recentIndex=0;
uint32_t fingerprint(const char *id) {
  uint32_t h=2166136261UL;
  while(*id) {h^=(uint8_t)*id++;h*=16777619UL;}
  return h ? h : 1;
}
const __FlashStringHelper *fault=nullptr;
const __FlashStringHelper *pendingFault=nullptr;
bool emergencyLatched=false;
SafeHardwareAdapter hardware;
StaticJsonDocument<128> request; // zero-copy flat frames only
struct Button { bool raw; bool stable; uint32_t changed; } buttons[6];
const __FlashStringHelper *buttonName(uint8_t i) {
  switch(i) {case 0:return F("UP");case 1:return F("DOWN");case 2:return F("LEFT");case 3:return F("RIGHT");case 4:return F("YES");default:return F("NO");}
}
struct ButtonEvent {uint32_t seq;uint8_t button;bool pressed;};
ButtonEvent inputEvents[16];
uint8_t eventHead=0,eventCount=0;

bool outputFree() { return outputSize==0; }
void queue(JsonDocument &doc) {
  if(!outputFree()) return; // bounded: input events may drop; seq exposes gaps
  size_t size=measureJson(doc);
  if(doc.overflowed() || size>MAX_FRAME) return;
  outputSize=serializeJson(doc,output,sizeof(output));
  output[outputSize++]='\n'; outputOffset=0;
}
void pumpOutput() {
  if(!outputSize) return;
  int available=Serial.availableForWrite();
  size_t remaining=outputSize-outputOffset;
  size_t count=remaining < (size_t)available ? remaining : (size_t)available;
  if(count) outputOffset+=Serial.write((const uint8_t*)output+outputOffset,count);
  if(outputOffset==outputSize) {outputSize=0;outputOffset=0;}
}
void simple(const __FlashStringHelper *type) {
  StaticJsonDocument<128> doc;doc[F("v")]=1;doc[F("t")]=type;queue(doc);
}
void execution(const __FlashStringHelper *type,bool withStation=false) {
  StaticJsonDocument<192> doc;doc[F("v")]=1;doc[F("t")]=type;doc[F("commandId")]=commandId;
  if(withStation) {
    doc[F("station")]=target;
    doc[F("elapsedMs")]=elapsedMs;
  }
  queue(doc);
}
void trip(const __FlashStringHelper *code) {
  hardware.stop();moving=false;movingNotice=false;home=false;target=0;doneNotice=false;fault=code;pendingFault=code;
}
void status() {
  // PING and STATUS can arrive in one USB packet. Preserve the observation
  // request even when the single TX buffer is still sending PONG.
  statusPending=!outputFree();
  if(statusPending) return;
  StaticJsonDocument<192> doc;doc[F("v")]=1;doc[F("t")]=F("STATE");
  doc[F("state")]=hardware.emergency()?F("E_STOP"):moving?F("MOVING"):fault?F("FAULT"):home?F("READY"):target?F("TIMED_DONE"):F("AWAITING_HOME");
  if(!moving && target) doc[F("station")]=target;else doc[F("station")]=nullptr;
  doc[F("safe")]=hardware.configured() && !hardware.emergency() && !moving;
  if(moving) doc[F("commandId")]=commandId;else doc[F("commandId")]=nullptr;
  queue(doc);
}
bool canonicalUuid(const char *id) {
  if(!id || strlen(id)!=36) return false;
  bool nonzero=false;
  for(uint8_t i=0;i<36;i++) {
    if(i==8||i==13||i==18||i==23) {if(id[i]!='-') return false;}
    else {if(!((id[i]>='0'&&id[i]<='9')||(id[i]>='a'&&id[i]<='f')))return false;if(id[i]!='0')nonzero=true;}
  }
  return nonzero;
}
bool validNonce(const char *nonce) {
  if(!nonce || strlen(nonce)!=32)return false;
  for(uint8_t i=0;i<32;i++) if(!((nonce[i]>='0'&&nonce[i]<='9')||(nonce[i]>='a'&&nonce[i]<='f')))return false;
  return true;
}
void acknowledgeHello() {
  // On Uno the full response can use 223 bytes including copied flash strings.
  StaticJsonDocument<256> doc;doc[F("v")]=1;doc[F("t")]=F("HELLO_ACK");doc[F("nonce")]=helloNonce;doc[F("fw")]=F("1.0.3");
  JsonArray capabilities=doc.createNestedArray(F("cap"));
  capabilities.add(F("BUTTONS"));
  if(hardware.configured()) {
    capabilities.add(F("CONVEYOR"));
    capabilities.add(F("TIMED_CONVEYOR"));
    capabilities.add(F("CONFIGURABLE_TIMING"));
    JsonArray limits=doc.createNestedArray(F("pwmRange"));
    limits.add(DASTOR_PWM_MIN);
    limits.add(DASTOR_PWM_MAX);
  }
  queue(doc);
  if(outputFree()) {trip(F("HELLO_FAILED"));return;}
  helloNonce[0]='\0';
  handshaken=true;sequence=0;eventHead=0;eventCount=0;lastHost=millis();pendingFault=fault;
}
// ArduinoJson also accepts unquoted keys, duplicate keys and trailing bytes.
// Admit only the protocol's flat object of ASCII tokens and unsigned integers.
void skipSpaces(const char *&p) { while(*p==' ' || *p=='\t') ++p; }
bool token(const char *&p) {
  if(*p++!='"') return false;
  while((*p>='0' && *p<='9') || (*p>='a' && *p<='z') ||
        (*p>='A' && *p<='Z') || *p=='_' || *p=='-') ++p;
  return *p++=='"';
}
uint8_t fieldCount() {
  const char *p=input;
  skipSpaces(p);
  if(*p++!='{') return 0;
  for(uint8_t count=1;count<=6;++count) {
    skipSpaces(p);
    if(!token(p)) return 0;
    skipSpaces(p);
    if(*p++!=':') return 0;
    skipSpaces(p);
    if(*p=='"') {if(!token(p)) return 0;}
    else {
      const char *start=p;
      while(*p>='0' && *p<='9') ++p;
      if(p==start || p-start>5 || (p-start>1 && *start=='0')) return 0;
    }
    skipSpaces(p);
    if(*p=='}') {++p;skipSpaces(p);return p==input+inputSize ? count : 0;}
    if(*p++!=',') return 0;
  }
  return 0;
}
void processLine() {
  uint8_t fields=fieldCount();
  if(!fields || deserializeJson(request,input,inputSize) || request.size()!=fields) {trip(F("INVALID_JSON"));return;}
  if(!request.is<JsonObject>() || !request[F("v")].is<int>() || request[F("v")].as<int>()!=1 || !request[F("t")].is<const char*>()) {trip(F("INVALID_FRAME"));return;}
  const char *type=request[F("t")];
  if(strcmp_P(type,PSTR("HELLO"))==0) {
    if(request.size()!=3 || !validNonce(request[F("nonce")])) {trip(F("INVALID_HELLO"));return;}
    if(moving) trip(F("HOST_RECONNECTED"));
    home=false;target=0;doneNotice=false;
    handshaken=false;statusPending=false;
    memcpy(helloNonce,request[F("nonce")].as<const char*>(),sizeof(helloNonce));
    if(outputFree()) acknowledgeHello();
    return;
  }
  if(!handshaken)return;
  if(strcmp_P(type,PSTR("PING"))==0 && request.size()==2) {lastHost=millis();simple(F("PONG"));return;}
  if(strcmp_P(type,PSTR("STATUS"))==0 && request.size()==2) {status();return;}
  if(strcmp_P(type,PSTR("STOP"))==0 && request.size()==2) {trip(F("STOPPED"));return;}
  if(strcmp_P(type,PSTR("RESET_FAULT"))==0 && request.size()==2) {
    if(hardware.configured()&&!hardware.emergency()&&!moving) {home=false;target=0;doneNotice=false;fault=nullptr;pendingFault=nullptr;emergencyLatched=false;status();}
    else trip(F("UNSAFE_RESET"));return;
  }
  if(strcmp_P(type,PSTR("CONFIRM_HOME"))==0 && request.size()==2) {
    if(fault || moving || !hardware.configured() || hardware.emergency() || doneNotice) {trip(F("UNSAFE_HOME"));return;}
    home=true;target=0;status();return;
  }
  bool test=strcmp_P(type,PSTR("TEST_TO"))==0;
  if((!test && strcmp_P(type,PSTR("MOVE_TO"))!=0) || request.size()!=6 || !canonicalUuid(request[F("commandId")]) || !request[F("station")].is<unsigned int>()) {trip(F("INVALID_COMMAND"));return;}
  const char *id=request[F("commandId")];
  unsigned int requested=request[F("station")];
  if(requested<1 || requested>6) {trip(F("INVALID_STATION"));return;}
  if(!request[F("durationMs")].is<uint16_t>()) {trip(F("INVALID_DURATION"));return;}
  uint16_t ms=request[F("durationMs")];
  if(ms<100 || ms>=MOVE_TIMEOUT_MS) {trip(F("INVALID_DURATION"));return;}
  if(!request[F("pwm")].is<uint8_t>()) {trip(F("INVALID_PWM"));return;}
  uint8_t pwm=request[F("pwm")];
  if(!pwm || (hardware.configured() && (pwm<DASTOR_PWM_MIN || pwm>DASTOR_PWM_MAX))) {trip(F("INVALID_PWM"));return;}
  if(strcmp(id,commandId)==0) {
    if(moving && requested==target && ms==durationMs && pwm==activePwm && test==activeTest) execution(F("ACK"));
    else trip(F("DUPLICATE_ID"));
    return;
  }
  uint32_t hash=fingerprint(id);
  for(uint8_t i=0;i<8;i++) if(recent[i]==hash) {trip(F("DUPLICATE_ID"));return;}
  if(moving) {trip(F("CONFLICTING_MOTION"));return;}
  if(fault || !hardware.configured() || hardware.emergency() || !home) {trip(F("NOT_READY"));return;}
  if(!outputFree())return; // no motion without ability to queue ACK
  strncpy(commandId,id,sizeof(commandId));target=(uint8_t)requested;
  execution(F("ACK"));
  if(outputFree()) {trip(F("ACK_FAILED"));return;}
  recent[recentIndex++ % 8]=hash;
  lastHost=millis();
  home=false;
  durationMs=ms;activePwm=pwm;activeTest=test;
  if(!hardware.move(pwm)) {trip(F("DRIVER_NOT_READY"));return;}
  moveStarted=millis();moving=true;movingNotice=true;
}
void setup() {
#ifdef __AVR__
  MCUSR=0;wdt_disable();
#endif
  hardware.begin();hardware.stop();
  for(uint8_t i=0;i<6;i++) {pinMode(BUTTON_PINS[i],INPUT_PULLUP);bool pressed=digitalRead(BUTTON_PINS[i])==LOW;buttons[i]={pressed,pressed,0};}
  Serial.begin(SERIAL_BAUD);
  fault=hardware.configured()?F("BOOT_UNVERIFIED"):F("NOT_CONFIGURED");
#ifdef __AVR__
  wdt_enable(WDTO_1S);
#endif
}
void loop() {
#ifdef __AVR__
  wdt_reset();
#endif
  uint32_t now=millis();
  if(hardware.emergency() && !emergencyLatched) {trip(F("E_STOP"));emergencyLatched=true;}
  if(handshaken && (uint32_t)(now-lastHost)>=HOST_TIMEOUT_MS) {
    trip(F("HOST_TIMEOUT"));handshaken=false;
  }
  if(moving) {
    uint32_t elapsed=now-moveStarted;
    if(elapsed>=MOVE_TIMEOUT_MS) trip(F("MOVE_TIMEOUT"));
    else if(elapsed>=durationMs) {
      hardware.stop();
      elapsedMs=(uint16_t)(millis()-moveStarted);
      moving=false;
      if(elapsedMs>=MOVE_TIMEOUT_MS) trip(F("MOVE_TIMEOUT"));
      else doneNotice=true;
    }
  }
  pumpOutput();
  if(outputFree() && helloNonce[0]) acknowledgeHello();
  else if(outputFree() && pendingFault) {
    StaticJsonDocument<128> doc;doc[F("v")]=1;doc[F("t")]=F("FAULT");doc[F("code")]=pendingFault;queue(doc);pendingFault=nullptr;
  } else if(outputFree() && movingNotice) {execution(F("MOVING"));movingNotice=false;}
  else if(outputFree() && doneNotice) {execution(F("TIMED_DONE"),true);doneNotice=false;}
  else if(outputFree() && statusPending && handshaken) status();
  // Bound serial work each iteration so input floods cannot starve safety checks.
  uint8_t budget=32;
  while(budget-- && Serial.available()) {
    char c=(char)Serial.read();
    if(c=='\n') {
      if(inputSize && input[inputSize-1]=='\r') --inputSize;
      if(!discarding && inputSize) {input[inputSize]='\0';processLine();}
      inputSize=0;discarding=false;
    }
    else if(!discarding) {if(inputSize>=MAX_FRAME) {discarding=true;inputSize=0;trip(F("FRAME_TOO_LARGE"));}else input[inputSize++]=c;}
  }
  now=millis(); // sample time after bounded serial work
  for(uint8_t i=0;i<6;i++) {
    bool pressed=digitalRead(BUTTON_PINS[i])==LOW;
    if(pressed!=buttons[i].raw) {buttons[i].raw=pressed;buttons[i].changed=now;}
    if(pressed!=buttons[i].stable && (uint32_t)(now-buttons[i].changed)>=DEBOUNCE_MS) {
      buttons[i].stable=pressed;sequence++;
      if(handshaken && eventCount<16) {inputEvents[(eventHead+eventCount)%16]={sequence,i,pressed};eventCount++;}
    }
  }
  if(handshaken && outputFree() && eventCount) {
    ButtonEvent &event=inputEvents[eventHead];
    StaticJsonDocument<160> doc;doc[F("v")]=1;doc[F("t")]=F("BTN");doc[F("seq")]=event.seq;doc[F("b")]=buttonName(event.button);doc[F("edge")]=event.pressed?F("PRESS"):F("RELEASE");queue(doc);
    eventHead=(eventHead+1)%16;eventCount--;
  }
}
