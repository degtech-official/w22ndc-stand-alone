# Модели, звук и оформление

[На главную](../README.md) · [Галерея](screens/README.md)

## Игра

Выпуск 0.0.46-alpha-00 использует [модели W22NDC](https://github.com/degtech-official/w22ndc-demo-client/tree/v0.0.46-00/public/models) и [правила «Полного уничтожения»](https://w22ndc.sknt.ru/pvp/ffa/). В каталоге [assets](../assets) лежат три уровня детализации, описание мест установки деталей и высоты опор. У цеха есть отдельные подвижные узлы. Выдвижные секции кузова, подкатные тележки и приёмное оборудование строятся в клиенте при отрисовке.

Материал игрового поля использует [Dirt Aerial 03](https://polyhaven.com/a/dirt_aerial_03) и [Rocks Ground 02](https://polyhaven.com/a/rocks_ground_02) автора Rob Tuytel под [CC0](https://polyhaven.com/license). Из карт цвета, нормалей и затенения собрали [текстуру грунта](build.md#как-подготовлена-текстура-грунта) для трёх уровней качества.

Сцены меню поставляются как последовательности кадров Motion JPEG. «Ночной поиск» поставлен для Stand-alone в Blender с нашим сборщиком M, рабочим манипулятором и деталями W22NDC. Звук сцены записан в стерео. Музыку и звуки механизмов в клиенте создаёт [аудиомодуль](../native/src/audio.rs). В игровых записях дроны и цех движутся по состоянию конкретного матча.

Шрифты интерфейса входят в поставку с условиями [Golos Text](../assets/type/GolosText-OFL.txt) и [IBM Plex Mono](../assets/type/IBMPlexMono-OFL.txt). Версии библиотек зафиксированы в [Cargo.lock](../native/Cargo.lock).

## Макеты и исходные материалы концепта

Публичная основа для сравнения — [демонстрационный клиент W22NDC](https://github.com/degtech-official/w22ndc-demo-client/tree/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7) и [адаптер MCP](https://github.com/degtech-official/w22ndc-mcp/tree/4571848377f2e798f1c4e19b5dba3c1be6e3bfd7) выпуска `0.0.41-00`. Это номер исходных проектов. Концепту отдельная версия игры не присвоена.

- [Описание FFA и управления](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/README.md), [параметры экономики и боя](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/ffa-rules.js) и [правила «Полного уничтожения»](https://w22ndc.sknt.ru/pvp/ffa/) служат ориентиром для механик. Схема соединения, настраиваемый сид, автоподбор комплектов и изменение клиентской логики относятся к предложениям для Stand-alone.
- Стилистика «Шасси», [визуальный гайд](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/docs/visual-style.md), [знак](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/chassis-mark.png) и [иллюстрация на главном экране](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/rts-hero.webp) взяты из W22NDC.
- Дроны составлены из [моделей корпусов и модулей](https://github.com/degtech-official/w22ndc-demo-client/tree/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/models/game). Для постановочных сцен использованы [модели окружения](https://github.com/degtech-official/w22ndc-demo-client/tree/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/models/world). В [Студии](https://w22ndc.sknt.ru/artbook/studio/#precision-m) можно повернуть установленное орудие и сравнить [два места цеха](https://w22ndc.sknt.ru/artbook/studio/#twin-bay). Ракурс, свет, размещение объектов и разметка подготовлены для концепта. Поле и модели отрисованы в Blender, поверх них наложен интерфейс.
- Линии высот в комнате и обзоре получены из [сетки рельефа FFA](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/ffa-terrain.js). Препятствия и маршруты на макетах иллюстрируют работу управления. Это не запись матча.
- Для интерфейса использованы [Golos Text](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/GolosText.ttf) и [IBM Plex Mono](https://github.com/degtech-official/w22ndc-demo-client/blob/e91dc8fea81618b52beb55cd27cfe32f1ef1f1d7/public/IBMPlexMono-Regular.ttf). Условия SIL Open Font License 1.1 доступны для [Golos Text](credits/GolosText-OFL.txt) и [IBM Plex Mono](credits/IBMPlexMono-OFL.txt).

Ссылки на сетевые принципы и ограничения синхронного расчёта приведены в [разборе подходов](network.md), на протокол и адаптер — в [описании подключения нейросети](assistant.md).
