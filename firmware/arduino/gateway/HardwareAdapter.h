#pragma once
#include "HardwareConfig.h"

class SafeHardwareAdapter {
public:
  void begin() {
    digitalWrite(ENA_PIN, LOW);
    pinMode(ENA_PIN, OUTPUT);
    pinMode(IN1_PIN, OUTPUT);
    pinMode(IN2_PIN, OUTPUT);
    pinMode(ESTOP_FEEDBACK_PIN, INPUT_PULLUP);
    stop();
  }
  bool configured() const { return DASTOR_REAL_HARDWARE == 1; }
  bool emergency() const { return digitalRead(ESTOP_FEEDBACK_PIN) == HIGH; }
  bool move() {
    if (!configured() || emergency() || !MOTOR_PWM) return false;
    digitalWrite(IN2_PIN, LOW);
    digitalWrite(IN1_PIN, HIGH);
    analogWrite(ENA_PIN, MOTOR_PWM);
    return true;
  }
  void stop() {
    digitalWrite(ENA_PIN, LOW); // disconnect PWM and coast
    digitalWrite(IN1_PIN, LOW);
    digitalWrite(IN2_PIN, LOW);
  }
};
