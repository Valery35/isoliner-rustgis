# Isoliner для RustGIS - журнал публикаций

Общий список площадок и их приёмы - `C:\Dev\planetx-lite\doc\PUBLISH.md`.
Тексты выпуска лежат в `site/release_rustgis_<номер>.md` (описание на
GitHub) и `site/posts_rustgis_<номер>_social.md` (посты).

### Isoliner для RustGIS 0.1.50 — 6 декабря 2026 года

[Предварительный выпуск Windows](https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.50), 2 153 169 байт. SHA-256 `73072a291bfe4a94c3585d6b592c6469854c6db7c08f6f5c03122b355efbeb7f` сверена после скачивания. [Тесты Windows, проверка пустых карт и упаковка](https://github.com/Valery35/isoliner-rustgis/actions/runs/47645060093). [Заявка на обновление каталога](https://github.com/opengeos/rustgis-plugins/pull/123). [Текст для страницы сайта](../site/isoliner_rustgis_landing.html) и [анонс на двух языках](../site/posts_rustgis_0.1.50_social.md).

### Isoliner для RustGIS 0.1.23 - 27 ноября 2026 года

Группы на вкладке ленты и в панели инструментов приведены в точное
соответствие с модулем QGIS: `1. Гриды и кригинг`, `2. Топография`,
`2. Топография: диагностика`, `3. Дополнительные инструменты`, `4. Разрез`,
`5. Геологическая модель`, `6. Гидрология`, `7. Фрактальный анализ`,
`8. Обмен файлами`, `9. Оседания`. Команда `about` теперь выводит
уведомление с версией и количеством инструментов. Добавлен
`doc/NOT_IMPLEMENTED.md` со списком нереализованных инструментов.
Тесты и clippy проходят. Пакет `isoliner-0.1.23.rgplugin`, SHA-256
`effd63ab27548d4400298cbe94ebb545d1ee7fa33bd9d1edc72bb9dc8475687c`.

| Площадка | Значение |
|---|---|
| GitHub | https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.23 |
| Dropbox | `ИИ\Isoliner\isoliner-0.1.23.rgplugin`, SHA-256 совпадает с GitHub |
| Telegram |  |
| ВК |  |
| Mastodon |  |
| X |  |
| LinkedIn |  |
| Facebook |  |
| Каталог RustGIS | PR #84: обновлять с 0.1.6 на 0.1.23? |
| Сайт informpp.ru | не обновлялся |
| RustGIS автора | 0.1.23 установлен вручную, требуется перезапуск приложения |

### Isoliner для RustGIS 0.1.22 - 27 ноября 2026 года

Лента Isoliner разложена на семь групп-меню, команды убраны из ленты
в выпадающие списки; состав команд и инструментов прежний. Тесты: 139
зелёных. Пакет `isoliner-0.1.22.rgplugin`, SHA-256
`a1da6f7d51e2fc1e1a1983298f2705f442833489bcd351aa745d6b7763e89070`.

| Площадка | Значение |
|---|---|
| GitHub | https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.22 |
| Dropbox | `ИИ\Isoliner\isoliner-0.1.22.rgplugin`, SHA-256 совпадает с GitHub |
| Telegram | ждёт автоматический пост бота по выпуску GitHub |
| ВК | https://vk.ru/im/channels/-241323398, запись 01:30 |
| Mastodon | https://en.osm.town/@Vaery35/117684673701385092 |
| X | https://x.com/Valery35/status/2126055409563652120 |
| LinkedIn | https://www.linkedin.com/feed/update/urn:li:share:7531822986971172864/ |
| Facebook | https://www.facebook.com/valery35/posts/pfbid02odUwPKMM4Q3pV2hVLUDQbYp7naCGSkfYQekk9h5c2WLy9bwb4JUfXcm97AuVA3krl |
| Каталог RustGIS | PR #84 обновлён до 0.1.22, открыт |
| Сайт informpp.ru | страница RustGIS Isoliner показывает выпуск 0.1.3; правка требует входа автора в Сайты Google |
| RustGIS автора | 0.1.22 установлен, вкладка проверена |

### Isoliner для RustGIS 0.1.21 - 26 ноября 2026 года

Выпуск закрывает работу 0.1.7-0.1.21, сделанную с другой машины: 22 новые
команды, группировка по разделам QGIS, пакет требует RustGIS 0.8.0. Тесты:
139 зелёных (`cargo test --release`). Пакет `isoliner-0.1.21.rgplugin`,
SHA-256 `673bfbc11c1649fb1332935a8ee2983f0f6500c87d1797295cf610bc1b37ef12`.

| Площадка | Значение |
|---|---|
| GitHub | https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.21 - пакет `isoliner-0.1.21.rgplugin`, SHA-256 совпадает с Dropbox |
| Dropbox | `ИИ\Isoliner\isoliner-0.1.21.rgplugin` |
| Telegram |  |
| Mastodon |  |
| X |  |
| LinkedIn |  |
| Facebook |  |
| ВК |  |
| Каталог RustGIS | на main 0.1.4; PR #84 обновлён до 0.1.21, открыт |
| Сайт informpp.ru | не обновлялся |
| RustGIS автора | 0.1.21 установлен, вкладка Isoliner проверена |

### Isoliner для RustGIS 0.1.6 - 26 ноября 2026 года

Выпуск по слову автора «двигай по плану». Пять растровых команд:
1.01 «2D Kriging», 3.03 «Вероятность превышения», 3.04 «Гидравлический
градиент», 9.01 «Наклоны и кривизна по оседаниям» и 9.02 «Горизонтальные
деформации». После синхронизации с рабочим компом в main добавлены
дополнительные инструменты (1.04, 1.12, 2.04–2.24, 4.01–4.10), они
войдут в следующие версии. Пакет `isoliner-0.1.6.rgplugin` собран с
тега `rustgis-v0.1.6` (коммит c36749f), SHA-256
`CFC4F9E15ED374603FD8DA9D507C89FC79BA01B6E357FF0ADF66D6F6888CA881`.

| Площадка | Запись |
|---|---|
| GitHub | https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.6 |
| Dropbox | `ИИ\Isoliner\isoliner-0.1.6.rgplugin` (SHA-256 совпадает с GitHub) |
| Telegram |  |
| Mastodon |  |
| X |  |
| LinkedIn | нужна ручная публикация |
| Facebook |  |
| ВК | нужна ручная публикация |
| Каталог RustGIS | https://github.com/opengeos/rustgis-plugins/pull/84 |
| Сайт informpp.ru | не обновлялся |
| RustGIS автора | установлена 0.1.6 через rustgis-cli, SHA-256 совпадает |

### Isoliner для RustGIS 0.1.5 - 25 ноября 2026 года

GitHub release уже создан, но полная раскрутка отложена. Версия
включена в 0.1.6.

| Площадка | Запись |
|---|---|
| GitHub | https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.5 |
| Dropbox | `ИИ\Isoliner\isoliner-0.1.5.rgplugin` |
| Telegram |  |
| Mastodon |  |
| X |  |
| LinkedIn | нужна ручная публикация |
| Facebook |  |
| ВК | нужна ручная публикация |
| Каталог RustGIS |  |
| Сайт informpp.ru | не обновлялся |
| RustGIS автора |  |

### Isoliner для RustGIS 0.1.4 - 25 ноября 2026 года

Выпуск по слову автора «Публикуй». Новая растровая команда 1.02
«Минимальная кривизна (точки → растр)» в группе «Топография»:
интерполяция точечного слоя методом бигармонии с натяжением, выход -
растр GeoTIFF float32. Расчёт в системе координат слоя через
`host.features`. Нижняя граница RustGIS 0.7.0 сохраняется.

| Площадка | Запись |
|---|---|
| GitHub | https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.4 |
| Dropbox | `ИИ\Isoliner\isoliner-0.1.4.rgplugin` |
| Telegram | https://t.me/qgis_isolines/238 |
| Mastodon | https://en.osm.town/@Vaery35/117674066044470917 |
| X | https://x.com/Valery35/status/2125373562764607827 |
| LinkedIn | нужна ручная публикация (диалог рекламных объявлений блокирует кнопку) |
| Facebook | https://www.facebook.com/valery35/posts/pfbid038HyKSTN9YBvmFeMue5BJw4fWSrzQPzq8vg1n9TvUf2qbPMCA4QeEH5KAZDQJo5o1l |
| ВК | нужна ручная публикация (канал, не стена) |
| Каталог RustGIS | https://github.com/opengeos/rustgis-plugins/pull/81 |
| Сайт informpp.ru | не обновлялся |
| RustGIS автора | установлена 0.1.4 |

### Isoliner для RustGIS 0.1.2 - 16 ноября 2026 года

Первый выпуск, метка `rustgis-v0.1.2`, по слову автора «Выпускай» в
чате расширения. Тринадцать инструментов модуля, своя вкладка ленты,
нижняя граница RustGIS 0.6.0.

| Площадка | Запись |
|---|---|
| GitHub | https://github.com/Valery35/isoliner-rustgis/releases/tag/rustgis-v0.1.2 - пакет `isoliner-0.1.2.rgplugin`, SHA-256 b45a2508...c652, скачанный с GitHub совпал с местным |
| Dropbox | `ИИ\Isoliner\isoliner-0.1.2.rgplugin`, прежних пакетов расширения там не было |
| Telegram | первый запуск процесса «Telegram о выпуске» прошёл без секретов. Автор завёл их, и 16.11 запуск 43767555057 перезапущен (попытка 2), Telegram ответил ok. Ручной запуск по метке GitHub отклонил («Workflow could not be run»), поэтому перезапускался запуск по выпуску. Пост в канал публикует нажатие автора |
| Mastodon | https://en.osm.town/@Vaery35/117622749668864068 |
| X | https://x.com/Valery35/status/2122090445480292402 |
| LinkedIn | https://www.linkedin.com/feed/update/urn:li:activity:7527856309895966720/ |
| Facebook | https://www.facebook.com/valery35/posts/pfbid0VyQxmGeZNUJz6Ruqy5rEwjXPA7FG9Nm3NC85k7MFfd1E6Px4a7BjLrmtmC5SBrcUl |
| ВК | https://vk.ru/wall-241229428_82 - запись на стене, статьи нет |
| Каталог RustGIS | заявка https://github.com/opengeos/rustgis-plugins/pull/66 (`registry/isoliner.json`, категории Analysis, Vector, Example), по слову автора «Подавай 0.1.2». В пакете 0.1.2 нет `homepage`, поле войдёт в следующую версию |
| Сайт informpp.ru | не обновлялся |
| RustGIS автора | стоит 0.1.1, 0.1.2 не ставилась |

### Общий выпуск руководств, 13 декабря 2026 года

[Выпуск на GitHub](https://github.com/Valery35/Valery35/releases/tag/manuals-2026-12-13) · [Комплект PDF и HTML](https://github.com/Valery35/Valery35/releases/download/manuals-2026-12-13/InformPP-GIS-Manuals-2026-12-13.zip)

13 вариантов программ, 13 русских и 12 английских руководств. К существующим выпускам добавлены PDF. Файлы программ и номера версий сохранены.

[VK](https://vk.ru/wall-241229428_92) · [Mastodon](https://en.osm.town/@Vaery35/117776469438005681) · [X](https://x.com/Valery35/status/2131928284867052014) · [Facebook](https://www.facebook.com/valery35/posts/pfbid036N3NWN7a7KupTTgXxPSyTRpkXcHL1h4Q2GKUAxy8srP2hiEe1WcFYWXzcY7sCPsjl) · [Telegram](https://t.me/qgis_isolines/272) · [LinkedIn](https://www.linkedin.com/feed/update/urn:li:activity:7537693988284461057/)

Telegram @rustgis не принял анонс. Бот не входит в канал.

- Isoliner-RustGIS 0.1.50 · preview · [PDF RU](https://github.com/Valery35/isoliner-rustgis/releases/download/rustgis-v0.1.50/Isoliner-RustGIS.pdf)
