import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import App, { ButtonPad, Conveyor } from "./App";
import { statusSchema, type Status } from "./api";
import { useUi } from "./store";
const status: Status = {
  tableNumbers: null,
  conveyor: {
    motorPwm: 160,
    stationDurationsMs: [2000, 2000, 5000, 5000, 8000, 8000],
    revision: 0,
    verified: Array(6).fill(false),
  },
  stationary: true,
  lastMotion: null,
  lastTests: Array(6).fill(null),
  pulsePwm: 160,
  pwmRange: [120, 180],
  state: "READY",
  usbConnected: true,
  handshakeComplete: true,
  safe: true,
  firmware: "1.0.3",
  capabilities: ["BUTTONS", "CONVEYOR", "CONFIGURABLE_TIMING"],
  sessionId: "session",
  position: 1,
  homeConfirmed: false,
  estimatedPosition: null,
  activeCommand: null,
  fault: null,
  backendConnected: false,
  enrolled: false,
  deviceId: null,
  browserSessionId: null,
  lastHeartbeat: null,
  paused: true,
  simulation: true,
  statistics: {
    frames: 2,
    invalid: 0,
    duplicates: 0,
    dropped: 0,
    buttonEvents: 0,
    reconnects: 0,
  },
  buttons: [],
  logs: [],
  history: [],
  settings: {
    backendUrl: "https://localhost:8443",
    allowLoopbackHttp: false,
    port: null,
    baud: 115200,
    autoConnect: false,
    minimizeToTray: true,
    theme: "dark",
    language: "ru",
    stationMapping: [1, 2, 3, 4, 5, 6],
  },
};
beforeEach(() => useUi.setState({ page: "Обзор" }));
describe("hardware controls", () => {
  it("all six simulated buttons send typed protocol input", () => {
    const act = vi.fn();
    render(<ButtonPad status={status} act={act} />);
    for (const label of ["Вверх", "Вниз", "Влево", "Вправо", "Да", "Нет"])
      fireEvent.click(
        screen.getByRole("button", { name: `Simulation: ${label}` }),
      );
    expect(act.mock.calls.map((c) => c[0].control.button)).toEqual([
      "UP",
      "DOWN",
      "LEFT",
      "RIGHT",
      "YES",
      "NO",
    ]);
  });
  it("real hardware buttons cannot be synthetically pressed", () => {
    const act = vi.fn();
    render(<ButtonPad status={{ ...status, simulation: false }} act={act} />);
    const button = screen.getByRole("button", { name: "Да" });
    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(act).not.toHaveBeenCalled();
  });
  it("validates snapshots before they reach the UI", () => {
    expect(statusSchema.safeParse(status).success).toBe(true);
    expect(
      statusSchema.safeParse({ ...status, state: "SUCCESS_WITHOUT_SENSOR" })
        .success,
    ).toBe(false);
  });
  it("renders offline state without fabricated readings", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <App />
      </QueryClientProvider>,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Веб-просмотр не подключён",
    );
    expect(screen.queryByText("Готов к работе")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Диагностика" }));
    expect(useUi.getState().page).toBe("Диагностика");
  });
});

it("separates local HOME from all six confirmed timed tests", () => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  const act = vi.fn();
  const device: Status = {
    ...status,
    simulation: false,
    position: null,
    state: "AWAITING_HOME",
    safe: false,
    capabilities: [...status.capabilities, "TIMED_CONVEYOR"],
  };
  const { rerender } = render(<Conveyor s={device} act={act} />);
  fireEvent.click(screen.getByRole("button", { name: "Подтвердить HOME" }));
  expect(act).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Подтверждаю" }));
  expect(act).toHaveBeenCalledWith({ type: "confirm_home", confirmed: true });
  expect(screen.getByRole("button", { name: "Тест 1" })).toBeDisabled();
  rerender(
    <Conveyor
      s={{ ...device, state: "READY", homeConfirmed: true, safe: true }}
      act={act}
    />,
  );
  for (const [i, ms] of [2000, 2000, 5000, 5000, 8000, 8000].entries()) {
    fireEvent.click(screen.getByRole("button", { name: "Тест " + (i + 1) }));
    fireEvent.click(screen.getByRole("button", { name: "Подтверждаю" }));
    expect(act).toHaveBeenLastCalledWith({
      type: "calibrate",
      station: i + 1,
      duration_ms: ms,
      pulse: false,
      pwm: 160,
      confirmed: true,
    });
  }
});

it("edits seconds and PWM without motion and explicitly saves all stations", () => {
  const act = vi.fn();
  const device = {
    ...status,
    simulation: false,
    backendConnected: true,
    homeConfirmed: true,
    pulsePwm: null,
    tableNumbers: [11, 12, 42, 55, 63, 78],
  };
  const { rerender } = render(<Conveyor s={device} act={act} />);
  expect(screen.getByText("Столик 42")).toBeInTheDocument();
  const save = screen.getByRole("button", { name: "Сохранить настройки" });
  const input = screen.getByLabelText("Время станции 3, с");
  fireEvent.change(input, { target: { value: "4.3501" } });
  expect(save).toBeDisabled();
  fireEvent.change(input, { target: { value: "4,25" } });
  fireEvent.click(screen.getByRole("button", { name: "Станция 3, +100 мс" }));
  expect(input).toHaveValue("4.35");
  fireEvent.change(screen.getByLabelText("PWM"), { target: { value: "181" } });
  expect(save).toBeDisabled();
  fireEvent.change(screen.getByLabelText("PWM"), { target: { value: "149" } });
  expect(screen.getByRole("button", { name: "Тест 3" })).toBeDisabled();
  expect(act).not.toHaveBeenCalled();
  fireEvent.click(save);
  expect(act).toHaveBeenCalledWith({
    type: "save_conveyor",
    revision: 0,
    motor_pwm: 149,
    station_durations_ms: [2000, 2000, 4350, 5000, 8000, 8000],
  });
  fireEvent.click(screen.getByRole("button", { name: "100 мс" }));
  expect(act).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("button", { name: "Подтверждаю" }));
  expect(act).toHaveBeenLastCalledWith({
    type: "calibrate",
    station: 1,
    pwm: 149,
    duration_ms: 100,
    pulse: true,
    confirmed: true,
  });
  rerender(
    <Conveyor
      s={{
        ...device,
        stationary: false,
        state: "CALIBRATING",
        activeCommand: "test",
      }}
      act={act}
    />,
  );
  expect(input).toBeDisabled();
  expect(save).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "STOP" }));
  expect(act).toHaveBeenLastCalledWith({ type: "stop" });
});
it("keeps older firmware in input-only mode", () => {
  render(
    <Conveyor
      s={{ ...status, pwmRange: null, firmware: "1.0.2" }}
      act={vi.fn()}
    />,
  );
  expect(screen.getByText(/Доступны только кнопки/)).toBeVisible();
  expect(screen.getByRole("button", { name: "100 мс" })).toBeDisabled();
});

it("requires separate confirmation of a station and a test pulse", () => {
  const act = vi.fn();
  const test = {
    commandId: "test",
    durationMs: 100,
    motorPwm: 160,
    revision: 0,
    elapsedMs: 101,
    approved: false,
    outcome: "TIMED_DONE",
    pulse: true,
  };
  const device: Status = {
    ...status,
    simulation: false,
    state: "TIMED_DONE",
    homeConfirmed: false,
    safe: false,
    lastTests: [test, null, null, null, null, null],
    lastMotion: {
      ...test,
      targetStation: 1,
      startedAt: "2026-12-15T00:00:00Z",
      test: true,
      simulation: false,
    },
  };
  render(<Conveyor s={device} act={act} />);
  fireEvent.click(
    screen.getByRole("button", { name: "Подтвердить результат" }),
  );
  expect(screen.getByRole("dialog")).toHaveTextContent(
    "Импульс не подтверждает калибровку станции",
  );
  expect(act).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Подтверждаю" }));
  expect(act).toHaveBeenCalledWith({
    type: "approve_test",
    command_id: "test",
    confirmed: true,
  });
});
