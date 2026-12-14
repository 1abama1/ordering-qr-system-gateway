#pragma once
#include <cstdint>
#include <string>
using __FlashStringHelper = char;
#define F(x) x
#define PSTR(x) x
#define strcmp_P strcmp
enum { LOW, HIGH, INPUT_PULLUP, OUTPUT, A0=14 };
uint32_t now;
int pins[20], starts;
uint32_t millis() { return now; }
void pinMode(int p,int mode) { if(mode==INPUT_PULLUP) pins[p]=HIGH; }
int digitalRead(int p) { return pins[p]; }
void digitalWrite(int p,int level) { pins[p]=level; }
void analogWrite(int p,int pwm) { pins[p]=pwm; if(pwm) ++starts; }
struct Port {
  std::string rx,tx;
  void begin(int) {}
  int available() { return !rx.empty(); }
  int availableForWrite() { return 16; }
  char read() { char c=rx.front();rx.erase(0,1);return c; }
  size_t write(const uint8_t* data,size_t size) {
    tx.append(reinterpret_cast<const char*>(data),size);
    return size;
  }
} Serial;
