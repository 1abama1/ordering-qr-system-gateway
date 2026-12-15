# DASTOR · калибровка и пульт · 15 декабря 2026

**Программный путь проверен. Допуска к движению на стенде пока нет.** Диапазон PWM под нагрузкой не проверен. На плату ничего не загружалось, USB не открывался, мотор не включался. Сборка по умолчанию разрешает только кнопки. Рабочие данные Gateway не изменялись.

[Сборка, подключение, первый пуск и проверка 6 станций](../firmware/arduino/README.md) · [Serial](../docs/SERIAL_PROTOCOL.md) · [Пульт](https://github.com/1abama1/ordering-qr-system-front/blob/2f1728f5a72d26290f4b3a9a2574e67c400df808/docs/PHYSICAL_CONTROLLER.md)

## Что изменено

В проекте уже были контракт hardware.v1, вычисление станции по заказу, последовательность ACK и MOVING, локальный TEST_TO, таймер, ручной HOME, STOP, аварийная блокировка, watchdog, журнал команд SQLite и отдельные подтверждения прибытия и получения. Сохранены пины, 115200 бод, ArduinoJson 6.21.5 и сроки контроля связи и движения.

Старая прошивка выбирала время реальной доставки из STATION_MS, а форму теста хранил React. Теперь Rust берёт PWM и длительность из одной сохранённой ревизии. Номер станции по-прежнему определяет Backend. Для отображения столиков Gateway запрашивает фактические номера опциональным заголовком X-Dastor-Table-Numbers. При отсутствии данных панель не подставляет индекс как номер столика.

### Где хранятся параметры

В каталоге app_local_data_dir приложения используется gateway.db. Профили Windows расположены в `%LOCALAPPDATA%\com.dastor.hardware-gateway` и `%LOCALAPPDATA%\com.dastor.hardware-gateway.local`. Профили независимы. Для Backend на localhost запускайте из корня Gateway `npm.cmd run desktop:dev -- --config src-tauri/tauri.local.conf.json`. Релиз требует HTTPS.

* В metadata по ключу conveyor лежат motorPwm, stationDurationsMs, revision и шесть отметок verified. При отсутствии записи начальные параметры равны 160 и [2000, 2000, 5000, 5000, 8000, 8000] мс. Все станции изначально не проверены. Повреждённая запись блокирует запуск агента.
* Кнопка сохранения требует паузы, свежего неподвижного STATUS, поддерживаемой платы, допустимых значений, текущей ревизии и отсутствия активной или ожидающей подтверждения команды. Изменение времени снимает проверку соответствующей станции. Другой PWM требует новых проверок. В симуляторе изменения действуют только до выхода из режима. Результаты последних тестов относятся к текущему подключению.
* Перед записью команды в Serial таблица motion_snapshots получает UUID, targetStation, durationMs, motorPwm, revision, startedAt, test и simulation. startedAt относится к формированию команды Gateway. После фиксации SENT повторного запуска по тому же ID нет. Для реальной доставки нужны сохранённая проверка выбранной станции и PWM в диапазоне подключённой платы. Непроверенная цель отклоняется, поэтому до возобновления приёма проверьте все шесть.
* Существующие commands, journal и outbox сохраняются. Локальный TEST_TO проходит через тот же контроллер и локальный журнал, в очередь событий заказа он не попадает.

### Serial и защита

JSON Lines v1. Прошивка 1.0.3 объявляет BUTTONS, CONVEYOR, TIMED_CONVEYOR, CONFIGURABLE_TIMING и pwmRange только при настроенном приводе. Прошивки 1.0.x без согласованной поддержки движения сохраняют ввод с кнопок. Старый Gateway нужно обновить до смены прошивки. Образец из тестового стенда ниже не задаёт рабочий PWM.

```json
{"v":1,"t":"MOVE_TO","commandId":"abcdef12-2222-3333-4444-000000000013","station":3,"durationMs":4350,"pwm":149}
```

TEST_TO имеет те же поля и собственный UUID. Обе команды требуют станцию 1–6, целые миллисекунды 100–13999 и PWM 1–255 в заданном при сборке диапазоне. Устаревшие и некорректные форматы не запускают привод. Порог контроля Arduino 14 с, Gateway 15 с, ожидание ACK 2 с, потеря PING 3 с.

D6 управляет ENA. При пуске D4 высокий, D5 низкий. При остановке все три выхода низкие. После включения PWM запускается отсчёт millis(). По окончании прошивка снимает ENA и передаёт TIMED_DONE с elapsedMs. Это время по часам контроллера, без учёта HTTP и Serial. Без датчика положения или тока ни ACK, ни MOVING, ни истечение таймера не доказывают физическое движение или прибытие. Независимый E-stop обязателен. См. [таблицу управления L298 производителя ST](https://www.st.com/resource/en/datasheet/l298.pdf) и [контроль опасной энергии](https://www.osha.gov/control-hazardous-energy).

## Результаты по кнопкам

В исходном Gateway BTN мог ждать завершения config, heartbeat, telemetry и отправки накопленных результатов. Выделен один последовательный обработчик с очередью на 32 события, общим HTTP-клиентом и обновляемым токеном. Проверяются устройство, сеанс, привязка и TTL 1500 мс. Повтора запросов и записи навигации на диск нет. Очередь Uno вмещает 16 событий. Debounce изменён с 50 на 20 мс. На программной модели проверены дребезг и шесть пар фронтов во время работы таймера.

Backend атомарно обновляет seq и состояние кнопок под блокировкой. Проверка активной привязки и прав сотрудника объединена в один запрос и повторяется при отправке. После commit события пульта идут в отдельную FIFO-очередь с одним потоком. Сохраняются eventId и seq. Выбор карточки уже был локальным. Включена мгновенная прокрутка, повтор UP/DOWN через 300 мс и затем каждые 120 мс. Смена контекста, диалог, RELEASE, потеря активного окна, привязки или срока останавливают повтор. У YES и NO автоповтора нет.

[Все 180 замеров в CSV](DASTOR_BUTTON_LATENCY.csv) отсортированы по времени внутри каждого прогона. Для каждого процентиля взят элемент с номером ceil(p × N) в отсортированном ряду с нумерацией от единицы.

| Участок | N PRESS | p50 | p95 | Максимум |
|---|---:|---:|---:|---:|
| Ввод в Serial-симулятор → приём HTTP на loopback, до выделения очереди | 40 | 1,18 | 306,20 | 414,50 |
| Тот же стенд, после выделения очереди | 40 | 1,04 | 1,16 | 1,71 |
| Повтор на финальном Gateway | 40 | 1,15 | 1,54 | 1,76 |
| Локальный POST → уведомление о фиксации React, промежуточная версия под параллельной нагрузкой | 30 | 125,30 | 295,73 | 332,76 |
| Локальный POST → уведомление о фиксации React, после оптимизации SQL без параллельных сборок | 30 | 44,14 | 61,30 | 100,76 |

В первых трёх строках WireMock намеренно задерживал heartbeat на 400 мс. В полном повторе проверен порядок всех 80 фронтов. Последние две строки используют Playwright, работающие Spring Boot, PostgreSQL, STOMP и Chrome. 30 чередующихся UP/DOWN и 30 RELEASE пришли с исходными идентификаторами в нужном порядке. Замер включает накладные расходы теста и получение сообщения консоли, заканчивается до проверки физической отрисовки экрана. Нагрузка двух прогонов различается. Вклад одной только оптимизации SQL по этим числам выделить нельзя.

На последнем стенде p50 / p95 по логам Backend составили 6,44 / 9,26 мс для аутентификации с декодированием, 13,12 / 20,91 для транзакции, 0,09 / 0,22 для ожидания публикации и 4,83 / 9,66 для отправки STOMP. Внутри транзакции проверка устройства и блокировка заняли 2,51 / 4,22 мс, валидация и обновление курсора 2,21 / 4,07, привязка и счётчик 4,47 / 7,94. Указаны вложенные и частично перекрывающиеся интервалы.

**Полный путь от контакта до экрана не измерен.** Времена разных прогонов складывать нельзя. Реальные дребезг, сериализация Uno, задержка USB и влияние питания двигателя не измерялись. Для удалённого прогона нужен отдельный тестовый Backend с привязанным клиентом. Через ngrok и Vercel тестовые заказы не отправлялись. Цель 100 мс и p95 до 150 мс на физическом пульте пока не подтверждена.

### Как воспроизвести измерения

Из корня Gateway выполните `cargo test --locked -p gateway-core --test device_workflow button_latency -- --ignored --nocapture`. Для трассировки запустите локальный Gateway с `$env:DASTOR_BUTTON_TRACE='1'`. В журнале debug видны parse_us для пакета, seq, eventId, queue_us и http_us. На Backend включите DEBUG для com.restaurant.ordering.hardware и com.restaurant.ordering.realtime.publisher. В консоли браузера включите Debug и сопоставляйте BTN по eventId и seq. Сравнивайте интервалы внутри каждого процесса по монотонным часам. Для физической проверки снимайте нажатие и экран в одном временном отсчёте.

Для отдельного программного стенда нужны Java 21, локальный контейнер PostgreSQL разработки, его настройки в общей папке .local и свежий JAR Backend. Репозитории Frontend и Backend должны лежать рядом. Из корня Frontend выполните

```powershell
$env:TIMED_E2E = '1'
$env:BUTTON_BENCH = '1'
.\scripts\test-hardware-local.ps1 -UseDevDocker -JdkHome $env:JAVA_HOME
```

Скрипт создаёт изолированную базу и сохраняет её после теста. Обычная база заказов для тестов не использовалась.

## Выполненные проверки

| Компонент | Итог |
|---|---|
| Backend | mvnw.cmd clean verify, 35 модульных и 66 интеграционных проверок, без пропусков |
| Frontend | typecheck, lint, build, 59 Vitest, 20 Playwright и ещё 3 сценария с реальным Backend прошли |
| Gateway | cargo fmt --all -- --check, clippy --workspace --all-targets --locked -- -D warnings, cargo test --workspace --locked. 32 проверки прошли, отдельный тест задержки также пройден. Cargo использовал копирование вместо hard links для кэша |
| Панель | npm test, 8 проверок. npm run build прошёл. Снимки сборки в Chrome с имитацией Tauri на 900 и 1280 пикселей без горизонтального переполнения |
| Прошивка | Arduino CLI, Uno AVR 1.8.6 и ArduinoJson 6.21.5. USB-only 16 088 байт flash и 1161 байт статической SRAM. Контрольная компиляция ветви привода 17 202 и 1170 байт соответственно. Осталось 878 байт для стека и временных данных, пиковый расход не измерен |
| Модель Uno | Оба нативных теста MSVC прошли. Проверены выходы, направление логических сигналов, отключение, загрузка, таймер с переполнением millis(), STOP, E-stop, тайм-ауты, неверные параметры, повторы и кнопки |

Регрессия device_workflow открывает SQLite, выполняет пробный импульс и тест станции 3, проверяет запрет записи при движении, подтверждает результат, сохраняет 4350 мс вместо 5000, перезапускает агент и подключает программный Serial заново. На выходе проверяется кадр MOVE_TO с 4350 мс и PWM 149, единственная отправка и доставка результата в тестовый HTTP API. Скетч с виртуальными GPIO отдельно проверяет D6 ровно до 4350 мс. В браузерном тесте программный Gateway подтверждает другой маршрут через настоящую привязку столика к станции 4. Эти стенды проверяют соседние участки по отдельности.


## Порядок работы на стенде

1. До разрешения специалиста используйте только симулятор или USB-only. Проверьте [схему и условия допуска](../firmware/arduino/README.md). Сверьте ENA без перемычки, внешнюю подтяжку к земле, общую землю, питание логики и силовой части, токи и нагрев, аварийную цепь, ограждения и крепления. Проверьте остановку и отсутствие самопуска независимо от ПО. Номинал 12 В 2 А не определяет допустимый PWM.
2. После измерений специалист задаёт пределы при сборке и отдельно прошивает контроллер с изолированным приводом. В [инструкции обновления](../firmware/arduino/README.md) разделены команды компиляции и ручной загрузки. Файлы compile-fixture-only предназначены исключительно для компиляционного теста. Не загружайте их на плату.
3. На паузе при отсутствии незавершённой доставки проверьте версию и диапазон. После устранения причины ошибки сбросьте fault, установите HOME, подтвердите осмотр. Убедитесь в отсутствии людей в зоне движения. Проверьте под контролем оператора импульс 100 мс и визуально подтвердите результат. Каждый новый пуск требует отдельного HOME. Перед доступом к ленте изолируйте питание, исключите повторное включение, дождитесь полной остановки.
4. На странице «Конвейер» введите длительность в секундах. После «Тест N» проверьте расстояние с типовым грузом, скорректируйте на ±100 или ±500 мс. Только если груз фактически на отметке, подтвердите результат до следующего HOME и сохраните настройки. Повторите для 1–6, проверьте повторяемость и значения после перезапуска. Сохранение привод не включает.
5. Для контрольной доставки проверьте соответствие столика и станции в админке. Подготовьте груз, подтвердите HOME, завершите необходимые осмотры и возобновите приём. Повар выбирает готовый заказ. Сверьте цель, UUID, ревизию, время и PWM в журнале Gateway. После ACK, MOVING и TIMED_DONE проверьте фактическое прибытие. В «В пути» подтвердите прибытие, затем в «Прибыли» отдельно отметьте получение. При несовпадении остановите приём и проведите осмотр без повторной отправки.

Не проверены на оборудовании направление вращения, длительность сигнала ENA осциллографом, выбег, проскальзывание, достаточность питания, аварийная цепь, потеря USB, сброс и работа watchdog на реальном приводе. Физическая калибровка и доставка остаются за оператором.

## Изменённые файлы

### ordering-qr-system-gateway

- [crates/gateway-core/src/backend.rs](../crates/gateway-core/src/backend.rs)
- [crates/gateway-core/src/controller.rs](../crates/gateway-core/src/controller.rs)
- [crates/gateway-core/src/domain.rs](../crates/gateway-core/src/domain.rs)
- [crates/gateway-core/src/persistence.rs](../crates/gateway-core/src/persistence.rs)
- [crates/gateway-core/src/protocol.rs](../crates/gateway-core/src/protocol.rs)
- [crates/gateway-core/src/runtime.rs](../crates/gateway-core/src/runtime.rs)
- [crates/gateway-core/src/simulator.rs](../crates/gateway-core/src/simulator.rs)
- [crates/gateway-core/tests/contracts.rs](../crates/gateway-core/tests/contracts.rs)
- [crates/gateway-core/tests/device_workflow.rs](../crates/gateway-core/tests/device_workflow.rs)
- [crates/gateway-core/tests/safety.rs](../crates/gateway-core/tests/safety.rs)
- [crates/gateway-core/tests/supervisor.rs](../crates/gateway-core/tests/supervisor.rs)
- [docs/HARDWARE_V1.md](../docs/HARDWARE_V1.md)
- [docs/SERIAL_PROTOCOL.md](../docs/SERIAL_PROTOCOL.md)
- [firmware/arduino/README.md](../firmware/arduino/README.md)
- [firmware/arduino/gateway/HardwareAdapter.h](../firmware/arduino/gateway/HardwareAdapter.h)
- [firmware/arduino/gateway/HardwareConfig.h](../firmware/arduino/gateway/HardwareConfig.h)
- [firmware/arduino/gateway/gateway.ino](../firmware/arduino/gateway/gateway.ino)
- [firmware/tests/timed.cpp](../firmware/tests/timed.cpp)
- [src-tauri/src/lib.rs](../src-tauri/src/lib.rs)
- [src/App.test.tsx](../src/App.test.tsx)
- [src/App.tsx](../src/App.tsx)
- [src/api.ts](../src/api.ts)
- [src/styles.css](../src/styles.css)

### ordering-qr-system-architecture

- [src/main/java/com/restaurant/ordering/hardware/contract/HardwareDtos.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/hardware/contract/HardwareDtos.java)
- [src/main/java/com/restaurant/ordering/hardware/controlsession/ControlSessionService.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/hardware/controlsession/ControlSessionService.java)
- [src/main/java/com/restaurant/ordering/hardware/device/DeviceController.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/hardware/device/DeviceController.java)
- [src/main/java/com/restaurant/ordering/hardware/device/DeviceService.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/hardware/device/DeviceService.java)
- [src/main/java/com/restaurant/ordering/hardware/input/HardwareInputService.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/hardware/input/HardwareInputService.java)
- [src/main/java/com/restaurant/ordering/hardware/realtime/HardwareRealtime.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/hardware/realtime/HardwareRealtime.java)
- [src/main/java/com/restaurant/ordering/hardware/security/DeviceRequestPolicy.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/hardware/security/DeviceRequestPolicy.java)
- [src/main/java/com/restaurant/ordering/realtime/config/RealtimeExecutorConfig.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/realtime/config/RealtimeExecutorConfig.java)
- [src/main/java/com/restaurant/ordering/realtime/publisher/RealtimePublisher.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/realtime/publisher/RealtimePublisher.java)
- [src/main/java/com/restaurant/ordering/realtime/security/StompSessions.java](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/java/com/restaurant/ordering/realtime/security/StompSessions.java)
- [src/main/resources/contracts/hardware.v1.schema.json](https://github.com/1abama1/ordering-qr-system-architecture/blob/40720eddbf7ef8d075e8fc295a57854f39346d33/src/main/resources/contracts/hardware.v1.schema.json)

### ordering-qr-system-front

- [docs/PHYSICAL_CONTROLLER.md](https://github.com/1abama1/ordering-qr-system-front/blob/2f1728f5a72d26290f4b3a9a2574e67c400df808/docs/PHYSICAL_CONTROLLER.md)
- [src/features/hardware/HardwareProvider.tsx](https://github.com/1abama1/ordering-qr-system-front/blob/2f1728f5a72d26290f4b3a9a2574e67c400df808/src/features/hardware/HardwareProvider.tsx)
- [src/features/hardware/navigation.ts](https://github.com/1abama1/ordering-qr-system-front/blob/2f1728f5a72d26290f4b3a9a2574e67c400df808/src/features/hardware/navigation.ts)
- [tests/e2e/hardware.real.spec.ts](https://github.com/1abama1/ordering-qr-system-front/blob/2f1728f5a72d26290f4b3a9a2574e67c400df808/tests/e2e/hardware.real.spec.ts)
