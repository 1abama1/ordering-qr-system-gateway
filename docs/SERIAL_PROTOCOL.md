# Serial Protocol v1

115200 baud по умолчанию, 8N1. UTF-8 JSON Lines, до 256 байт JSON без LF; CRLF принимается. Пустые строки игнорируются. Переполненная строка отбрасывается целиком до LF. Gateway не падает на broken UTF-8, JSON, неизвестных полях/типах и неверных диапазонах. Входной chunk <=512 байт; долговременный RX buffer <=256.

| Направление | JSON |
|---|---|
| Host → controller | `{"v":1,"t":"HELLO","nonce":"32 lowercase hex characters"}` |
| Controller → host, USB-only | `{"v":1,"t":"HELLO_ACK","nonce":"same nonce","fw":"1.0.3","cap":["BUTTONS"]}` |
| Controller → host, привод настроен | `{"v":1,"t":"HELLO_ACK","nonce":"same nonce","fw":"1.0.3","cap":["BUTTONS","CONVEYOR","TIMED_CONVEYOR","CONFIGURABLE_TIMING"],"pwmRange":[120,180]}` |
| Host → controller | `{"v":1,"t":"STATUS"}` |
| Controller → host | `{"v":1,"t":"STATE","state":"READY","station":null,"safe":true,"commandId":null}` |
| Controller → host | `{"v":1,"t":"BTN","seq":14,"b":"UP","edge":"PRESS"}` |
| Host → controller | `{"v":1,"t":"CONFIRM_HOME"}` |
| Host → controller | `{"v":1,"t":"TEST_TO","commandId":"canonical non-nil UUID","station":3,"durationMs":4350,"pwm":149}` |
| Host → controller | `{"v":1,"t":"MOVE_TO","commandId":"canonical non-nil UUID","station":3,"durationMs":4350,"pwm":149}` |
| Controller → host | `{"v":1,"t":"ACK","commandId":"same UUID"}` |
| Controller → host | `{"v":1,"t":"MOVING","commandId":"same UUID"}` |
| Controller → host | `{"v":1,"t":"TIMED_DONE","commandId":"same UUID","station":3,"elapsedMs":4351}` |
| Controller → host | `{"v":1,"t":"FAULT","code":"MOVE_TIMEOUT"}` |
| Host → controller | `{"v":1,"t":"STOP"}` / `{"v":1,"t":"RESET_FAULT"}` |
| Liveness | `{"v":1,"t":"PING"}` → `{"v":1,"t":"PONG"}` |

UUID в реальном JSON состоит из 36 символов в нижнем регистре. Station 1..6, seq uint32 монотонен внутри serial-сессии. Кнопки UP/DOWN/LEFT/RIGHT/YES/NO, события PRESS/RELEASE. Gateway принимает firmware 1.0.x с BUTTONS и совпадающим nonce. Движение разрешено только для версии 1.0.3 со всеми четырьмя возможностями, корректным pwmRange и выполненными условиями безопасности. Числа PWM в примерах взяты из программного теста. Диапазон конкретного привода нужно установить по результатам измерений. Старые прошивки допускают только ввод с кнопок. Обновите Gateway до подключения новой прошивки. TIMED_CONVEYOR требует CONVEYOR. Вариант BUTTONS-only отвечает на HELLO, STATUS и PING, передаёт реальные кнопки и сообщает `safe=false`.

## Режим по времени

- После включения BOOT_UNVERIFIED. В состоянии покоя RESET_FAULT при отпущенном E-stop переводит плату в AWAITING_HOME, station=null. Новый HELLO сбрасывает HOME. Если он пришёл во время движения, фиксируется HOST_RECONNECTED.
- CONFIRM_HOME доступен только через локальный IPC с подтверждением. Это отметка ручной установки груза. Мотор выключен. Кадр STATE READY со station=null принимается только после локального подтверждения. При блокировке требуется ещё отдельный осмотр. Serial safe показывает отсутствие движения и разрыва D12 на настроенном устройстве. В heartbeat safe требует также готовность контроллера, свежий STATUS и отсутствие блокировки.
- MOVE_TO получает сохранённое время от HOME и PWM из SQLite Gateway. Обе команды требуют шесть уникальных полей, целые durationMs в пределах 100–13999 и pwm в пределах pwmRange (1–255). Прошивка отклоняет лишние поля, дроби и старый формат. TEST_TO принимает только локальное пробное время 100–13999 мс при приостановленном приёме. Команда активирует тот же путь управления мотором и защиты. В heartbeat тест отмечен CALIBRATING. Между пусками требуется заново установить груз и подтвердить HOME.
- ACK → MOVING → TIMED_DONE с одним commandId. В последнем кадре обязательны совпадающая station и elapsedMs от заданного времени до 13999 мс. Это разность millis() после выключения и после включения PWM, без Serial и сети. После отключения ENA возвращается STATE TIMED_DONE с расчётной станцией. STATUS без последовательности событий не завершает команду. Неверный порядок, другой ID, другая станция или ARRIVED от timed-контроллера не дают успешный результат.
- Плата помнит последний UUID и восемь отпечатков в RAM. Совпадение отпечатка может только отклонить пуск. Долговременную защиту от повтора обеспечивает журнал SQLite Gateway, включая перезапуск Uno. Не подключайте другого отправителя к порту.

После открытия USB Uno может reset: Gateway ждёт 1800 мс, отправляет новый случайный host nonce и выделяет UUID serial session epoch. Handshake timeout 4 с. Различаются transport-open, handshake, подтверждение старта и safe. Локальная session epoch не требует криптографического bootId Arduino. После reconnect никакие кнопки и движения не переигрываются.

ACK timeout 2 с, movement timeout Gateway 15 с, firmware 14 с. Host PING каждую секунду; firmware останавливает мотор при отсутствии PING 3 с. Gateway закрывает silent serial после 3,5 с. Serial write timeout 300 мс. Временные интервалы в motor controller используют монотонный clock/millis с корректным unsigned wrap на AVR.

TIMED_DONE сообщает о выключении ENA по таймеру. Физическое вращение, выбег и положение не измеряются. В hardware.v1 Gateway передаёт ACKNOWLEDGED, MOVING и TIMED_DONE со station. Backend ожидает визуальной проверки сотрудником через POST /api/hardware/deliveries/{id}/arrival с {"confirmed":true}. Получение отмечается через отдельный pickup. Расчётная станция не переносится в currentPosition.

STOP, потеря PING, E-stop или неопределённый исход снимают HOME. Восстановление требует осмотра, при необходимости RESET_FAULT, свежего STATUS, локального HOME и подтверждения проверки. При потере backend новые удалённые пуски запрещены, активный цикл по-прежнему ограничен локальным таймером и watchdog. Аппаратная аварийная цепь работает независимо.

Кнопки debounce 20 мс на AVR, bounded ring 16 событий, в Gateway отсутствует auto-repeat. Неизвестный RELEASE, повтор PRESS и seq <= предыдущего отбрасываются. TTL начинается на приёме Gateway, 1500 мс, backend обязан проверить TTL ещё раз. Session+seq не обеспечивает обнаружение физического возраста USB-буфера, поэтому после потери liveness сессия закрывается. Navigation очередь Gateway <=32, без retry и дискового replay.
