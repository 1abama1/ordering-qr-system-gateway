#pragma once
#include <Arduino.h>

// Opt in only after checking the independent power cutoff and ENA pull-down.
#ifndef DASTOR_REAL_HARDWARE
#define DASTOR_REAL_HARDWARE 0
#endif
constexpr uint8_t BUTTON_PINS[6] = {10, 11, 8, 9, 7, 2}; // UP DOWN LEFT RIGHT YES NO
constexpr uint16_t DEBOUNCE_MS = 50;
constexpr uint32_t SERIAL_BAUD = 115200;
constexpr uint8_t ENA_PIN = 6, IN1_PIN = 4, IN2_PIN = 5;
constexpr uint8_t ESTOP_FEEDBACK_PIN = 12; // NC to GND, open = trip
constexpr uint8_t CALIBRATION_POT_PIN = A0; // reserved, does not affect production runs
constexpr uint8_t MOTOR_PWM = 160;
constexpr uint16_t STATION_MS[6] = {2000, 2000, 5000, 5000, 8000, 8000};
constexpr uint32_t MOVE_TIMEOUT_MS = 14000;
constexpr uint32_t HOST_TIMEOUT_MS = 3000;
