#pragma once
#include <Arduino.h>

// Opt in only after checking the independent power cutoff and ENA pull-down.
#ifndef DASTOR_REAL_HARDWARE
#define DASTOR_REAL_HARDWARE 0
#endif
constexpr uint8_t BUTTON_PINS[6] = {10, 11, 8, 9, 7, 2}; // UP DOWN LEFT RIGHT YES NO
constexpr uint16_t DEBOUNCE_MS = 20;
constexpr uint32_t SERIAL_BAUD = 115200;
constexpr uint8_t ENA_PIN = 6, IN1_PIN = 4, IN2_PIN = 5;
constexpr uint8_t ESTOP_FEEDBACK_PIN = 12; // NC to GND, open = trip
constexpr uint8_t CALIBRATION_POT_PIN = A0; // reserved, does not affect production runs
// Commissioning limits are specific to the measured drive, not UI defaults.
#ifndef DASTOR_PWM_MIN
#define DASTOR_PWM_MIN 0
#endif
#ifndef DASTOR_PWM_MAX
#define DASTOR_PWM_MAX 0
#endif
static_assert((DASTOR_PWM_MIN == 0 && DASTOR_PWM_MAX == 0) ||
              (DASTOR_PWM_MIN >= 1 && DASTOR_PWM_MIN <= DASTOR_PWM_MAX && DASTOR_PWM_MAX <= 255),
              "Invalid commissioned PWM limits");
constexpr uint32_t MOVE_TIMEOUT_MS = 14000;
constexpr uint32_t HOST_TIMEOUT_MS = 3000;
