// Execute the sketch itself with deterministic millis, GPIO and serial IO.
#include <cassert>
#include <iostream>
#include <ArduinoJson.h>
#include "Arduino.h"
// Host VariantSlots are wider than on AVR.
template<size_t N> using HostDocument = StaticJsonDocument<N*4>;
#define StaticJsonDocument HostDocument
#ifndef DASTOR_REAL_HARDWARE
#define DASTOR_REAL_HARDWARE 1
#endif
#define DASTOR_PWM_MIN 120 // synthetic fixture limits, not commissioning data
#define DASTOR_PWM_MAX 180
#include "../arduino/gateway/gateway.ino"

void drain() { for(int i=0;i<48;++i) loop(); }
std::string command(std::string type,std::string extra="") {
  Serial.tx.clear();
  Serial.rx="{\"v\":1,\"t\":\""+type+"\""+extra+"}\n";
  drain();
  return Serial.tx;
}
void expect(const std::string &text,const std::string &part) {
  if(text.find(part)==std::string::npos) {
    std::cerr<<"Missing "<<part<<" in "<<text<<std::endl;
    std::abort();
  }
}
void hello() {
  expect(command("HELLO",",\"nonce\":\"0123456789abcdef0123456789abcdef\""),"TIMED_CONVEYOR");
}
void prepare() {
  expect(command("RESET_FAULT"),"AWAITING_HOME");
  expect(command("CONFIRM_HOME"),"READY");
  assert(home && !pins[6]);
}
std::string run(int station,int id,std::string ms="2000",std::string pwm="147",bool test=false) {
  return command(test?"TEST_TO":"MOVE_TO",
    ",\"station\":"+std::to_string(station)+",\"commandId\":\"abcdef12-2222-3333-4444-0000000000"
    +std::to_string(id)+"\",\"durationMs\":"+ms+",\"pwm\":"+pwm);
}
#if DASTOR_REAL_HARDWARE
int main() {
  setup(); pins[12]=LOW;
  hello();
  expect(Serial.tx,"CONFIGURABLE_TIMING");expect(Serial.tx,"\"pwmRange\":[120,180]");
  assert(!home && !moving && !pins[6]);
  Serial.tx.clear();
  Serial.rx="{\"v\":1,\"t\":\"PING\"}\n{\"v\":1,\"t\":\"STATUS\"}\n";
  drain();expect(Serial.tx,"PONG");expect(Serial.tx,"STATE");
  expect(run(1,10),"NOT_READY");
  prepare();
  expect(command("MOVE_TO",",\"station\":1,\"commandId\":\"00000000-0000-0000-0000-000000000000\""),"INVALID_COMMAND");
  prepare();
  expect(run(0,10),"INVALID_STATION");
  prepare();
  expect(run(7,10),"INVALID_STATION");
  prepare();
  expect(run(1,10,"14000"),"INVALID_DURATION");
  for(auto value: {"0","119","181","255","256","-1","147.0","1e2","null","true","\"147\"","0120","150,\"pwm\":150"}) {
    prepare();run(1,10,"200",value);expect(Serial.tx,"FAULT");assert(!moving);
  }
  for(auto value: {"0","99","65536","65537","-1","120.5","1e3","null","true","\"100\"","100}garbage"}) {
    prepare();run(1,10,value);expect(Serial.tx,"FAULT");assert(!moving);
  }
  static_assert(ENA_PIN==6 && IN1_PIN==4 && IN2_PIN==5 && ESTOP_FEEDBACK_PIN==12 && CALIBRATION_POT_PIN==A0);
  int expected[]={10,11,8,9,7,2};
  for(int i=0;i<6;i++) assert(BUTTON_PINS[i]==expected[i]);
  assert(!starts);
  const int times[]={2000,2000,4350,5000,8000,8000};
  for(int i=0;i<6;i++) {
    prepare();
    auto reply=run(i+1,11+i,std::to_string(times[i]));
    expect(reply,"ACK");expect(reply,"MOVING");
    assert(reply.find("ACK")<reply.find("MOVING") && !home && pins[6]==147 && pins[4] && !pins[5]);
    pins[BUTTON_PINS[i]]=LOW;drain(); now+=7; pins[BUTTON_PINS[i]]=HIGH; drain();now+=7;
    pins[BUTTON_PINS[i]]=LOW;drain();now+=19;drain();
    assert(Serial.tx.find("BTN")==std::string::npos);
    now++;drain();expect(Serial.tx,"PRESS");
    pins[BUTTON_PINS[i]]=HIGH;drain();now+=20;drain();expect(Serial.tx,"RELEASE");
    while(now-moveStarted+1000 < times[i]) {now+=1000;expect(command("PING"),"PONG");}
    now=moveStarted+times[i]-1;drain();assert(pins[6]);
    ++now;drain();expect(Serial.tx,"TIMED_DONE");
    expect(Serial.tx,"\"elapsedMs\":"+std::to_string(times[i]));
    assert(!pins[4] && !pins[5]);
    assert(!pins[6] && !home && !moving && starts==i+1);
    assert(Serial.tx.find("ARRIVED")==std::string::npos);
  }
  prepare();expect(run(6,16),"DUPLICATE_ID");
  prepare();expect(run(1,11),"DUPLICATE_ID");
  assert(starts==6);
  prepare();run(5,21);expect(run(4,22),"CONFLICTING_MOTION");assert(!pins[6]);
  prepare();run(6,23);now+=3000;drain();expect(Serial.tx,"HOST_TIMEOUT");
  assert(!pins[6] && !home && !handshaken);
  hello();prepare();run(4,24);pins[12]=HIGH;drain();expect(Serial.tx,"E_STOP");
  assert(!pins[6] && !home);pins[12]=LOW;
  prepare();run(1,25);hello();assert(!pins[6] && !home);
  prepare();run(1,26);
  const int running=starts;
  expect(run(1,26),"ACK");assert(starts==running && pins[6]);
  expect(command("STOP"),"STOPPED");assert(!pins[6] && !pins[4] && !pins[5]);
  prepare();run(1,29);
  expect(run(1,29,"2300"),"DUPLICATE_ID");assert(!pins[6]);
  prepare();run(1,30,"100","120");
  for(int pin: BUTTON_PINS) pins[pin]=LOW;
  drain();now+=20;drain();
  for(int pin: BUTTON_PINS) pins[pin]=HIGH;
  drain();now+=20;drain();
  now+=60;loop();assert(!pins[6]);drain();
  expect(Serial.tx,"TIMED_DONE");expect(Serial.tx,"RELEASE");
  prepare();run(2,27);now+=14000;lastHost=now;drain();expect(Serial.tx,"MOVE_TIMEOUT");
  assert(!pins[6] && !home);
  now=UINT32_MAX-80;lastHost=now; // rollover during the final pulse
  hello();prepare();run(1,28,"150","160",true);now+=150;drain();
  expect(Serial.tx,"TIMED_DONE");assert(!pins[6]);
  std::cout<<"Timed sketch checks passed\n";
}
#else
int main() {
  setup();
  const auto ack=command("HELLO",",\"nonce\":\"0123456789abcdef0123456789abcdef\"");
  expect(ack,"HELLO_ACK");
  expect(ack,"\"cap\":[\"BUTTONS\"]");
  expect(ack,"E_STOP"); // open NC feedback remains observable
  expect(command("PING"),"PONG");
  expect(command("STATUS"),"\"safe\":false");
  const char *names[]={"UP","DOWN","LEFT","RIGHT","YES","NO"};
  for(int i=0;i<6;i++) {
    Serial.tx.clear();
    pins[BUTTON_PINS[i]]=LOW;drain();now+=20;drain();
    expect(Serial.tx,std::string("\"b\":\"")+names[i]+"\",\"edge\":\"PRESS\"");
    Serial.tx.clear();
    pins[BUTTON_PINS[i]]=HIGH;drain();now+=20;drain();
    expect(Serial.tx,std::string("\"b\":\"")+names[i]+"\",\"edge\":\"RELEASE\"");
  }
  pins[12]=LOW;drain();
  expect(command("RESET_FAULT"),"UNSAFE_RESET");
  expect(command("CONFIRM_HOME"),"UNSAFE_HOME");
  expect(run(1,10),"NOT_READY");
  assert(!home && !moving && !pins[6] && starts==0);
  std::cout<<"USB-only sketch checks passed\n";
}
#endif
