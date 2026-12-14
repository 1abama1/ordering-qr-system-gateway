import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import App, { ButtonPad, Conveyor } from "./App";
import { statusSchema, type Status } from "./api";
import { useUi } from "./store";
const status: Status = {
  state: "READY",
  usbConnected: true,
  handshakeComplete: true,
  safe: true,
  firmware: "1.0.0",
  capabilities: ["BUTTONS", "CONVEYOR"],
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
      confirmed: true,
    });
  }
});
