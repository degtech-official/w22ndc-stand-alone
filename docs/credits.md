# Модели, звук и оформление

[На главную](../README.md) · [Галерея](screens/README.md)

## Игра

Выпуск 0.0.49-alpha-00 использует [модели W22NDC](https://github.com/degtech-official/w22ndc-demo-client/tree/v0.0.46-00/public/models) и [правила «Полного уничтожения»](https://w22ndc.sknt.ru/pvp/ffa/). В каталоге [assets](../assets) лежат три уровня детализации, описание мест установки деталей и высоты опор. У цеха есть отдельные подвижные узлы. Выдвижные секции кузова, подкатные тележки и приёмное оборудование строятся в клиенте при отрисовке.

Материал игрового поля использует [Dirt Aerial 03](https://polyhaven.com/a/dirt_aerial_03) и [Rocks Ground 02](https://polyhaven.com/a/rocks_ground_02) автора Rob Tuytel под [CC0](https://polyhaven.com/license). Из карт цвета, нормалей и затенения собрали [текстуру грунта](build.md#как-подготовлена-текстура-грунта) для трёх уровней качества.

В меню используется Motion JPEG. «Ночной поиск» длится 36 секунд. Две дорожки в 1920 × 1080 и 960 × 540 содержат по 2 160 кадров. У них общие часы воспроизведения и стереозвук. Сцена поставлена в Blender с машинами и деталями W22NDC. В начале над площадкой проходит разведчик S с двумя реактивными двигателями. Крупные планы показывают гусеницу сборщика M, захват процессора и фиксацию в кузове. Звуки игры создаёт [аудиомодуль](../native/src/audio.rs).

Для плит, обломков и отражений использованы материалы Poly Haven [Concrete Floor 01](https://polyhaven.com/a/concrete_floor_01), [Preconcrete Wall 001](https://polyhaven.com/a/preconcrete_wall_001), [Rubble](https://polyhaven.com/a/rubble) и [Workshop](https://polyhaven.com/a/workshop). Действует [лицензия CC0](https://polyhaven.com/license). Для настройки материалов и последующей обработки использовали студийные образцы, в том числе созданные с помощью ImageGen. Нейросети для воспроизведения ролика на компьютере игрока не требуются.

Шрифты интерфейса входят в поставку с условиями [Unbounded](../assets/type/Unbounded-OFL.txt), [Golos Text](../assets/type/GolosText-OFL.txt) и [IBM Plex Mono](../assets/type/IBMPlexMono-OFL.txt). Для заголовков использовано начертание 700 из [исходного вариативного шрифта](https://github.com/google/fonts/tree/main/ofl/unbounded), подготовленное с помощью FontTools. Версии библиотек зафиксированы в [Cargo.lock](../native/Cargo.lock).

## Макеты и исходные материалы концепта

Публичная основа для сравнения — [демонстрационный клиент W22NDC](https://github.com/degtech-official/w22ndc-demo-client/tree/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7) и [адаптер MCP](https://github.com/degtech-official/w22ndc-mcp/tree/4571848377f2e798f1c4e19b5dba3c1be6e3bfd7) выпуска `0.0.41-00`. Это номер исходных проектов. Концепту отдельная версия игры не присвоена.

- [Описание FFA и управления](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/README.md), [параметры экономики и боя](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/ffa-rules.js) и [правила «Полного уничтожения»](https://w22ndc.sknt.ru/pvp/ffa/) служат ориентиром для механик. Схема соединения, настраиваемый сид, автоподбор комплектов и изменение клиентской логики относятся к предложениям для Stand-alone.
- Стилистика «Шасси», [визуальный гайд](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/docs/visual-style.md), [знак](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/chassis-mark.png) и [иллюстрация на главном экране](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/rts-hero.webp) взяты из W22NDC.
- Дроны составлены из [моделей корпусов и модулей](https://github.com/degtech-official/w22ndc-demo-client/tree/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/models/game). Для постановочных сцен использованы [модели окружения](https://github.com/degtech-official/w22ndc-demo-client/tree/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/models/world). В [Студии](https://w22ndc.sknt.ru/artbook/studio/#precision-m) можно повернуть установленное орудие и сравнить [два места цеха](https://w22ndc.sknt.ru/artbook/studio/#twin-bay). Ракурс, свет, размещение объектов и разметка подготовлены для концепта. Поле и модели отрисованы в Blender, поверх них наложен интерфейс.
- Линии высот в комнате и обзоре получены из [сетки рельефа FFA](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/ffa-terrain.js). Препятствия и маршруты на макетах иллюстрируют работу управления. Это не запись матча.
- Для интерфейса использованы [Golos Text](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/GolosText.ttf) и [IBM Plex Mono](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/IBMPlexMono-Regular.ttf). Условия SIL Open Font License 1.1 доступны для [Golos Text](credits/GolosText-OFL.txt) и [IBM Plex Mono](credits/IBMPlexMono-OFL.txt).

Ссылки на сетевые принципы и ограничения синхронного расчёта приведены в [разборе подходов](network.md), на протокол и адаптер — в [описании подключения нейросети](assistant.md).
