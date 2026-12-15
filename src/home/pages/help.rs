//! Подсказка «?» в шапке страницы: по шагам подсвечивает кнопки и объясняет
//! простыми словами, что они делают. Как мастер Telegram, только по живой странице.

use crate::home::*;

/// Что подсветить.
pub(in crate::home) enum At {
    /// Первую кнопку такого вида на странице.
    Hit(fn(&Hit) -> bool),
    /// Отмеченную область (карточку без кнопок).
    Mark(&'static str),
}

pub(in crate::home) struct Step {
    pub at: At,
    pub title: &'static str,
    pub text: &'static str,
}

fn h(f: fn(&Hit) -> bool, title: &'static str, text: &'static str) -> Step {
    Step { at: At::Hit(f), title, text }
}

fn m(name: &'static str, title: &'static str, text: &'static str) -> Step {
    Step { at: At::Mark(name), title, text }
}

/// Шаги подсказки для страницы. Кнопки, которых сейчас нет на экране, пропускаются.
pub(in crate::home) fn steps(page: Page) -> Vec<Step> {
    match page {
        Page::Meter => vec![
            m("cpu", "Процессор", "Насколько занят «мозг» компьютера. Столбики — каждое ядро отдельно. Если всё время выше 80% — что-то сильно грузит ПК, загляни в «Блохи»."),
            m("mem", "Память", "Сколько оперативной памяти занято. Ближе к 100% компьютер начинает тормозить — закрой лишние вкладки и программы."),
            m("gpu", "Видеокарты", "Нагрузка видеокарты, её память и температура. Важно в играх и при работе с видео."),
            m("disk", "Диски", "Сколько места осталось на каждом диске. Красная полоска — места почти нет: загляни в «Лоток»."),
            m("net", "Сеть", "Скорость интернета прямо сейчас: ↓ — скачивание, ↑ — отдача."),
            m("bat", "Батарея", "Заряд и сколько осталось. «Держит 91%» — батарея со временем теряет ёмкость, это нормально."),
            m("pc", "Компьютер", "Температура и сколько компьютер работает без перезагрузки. Больше недели — стоит перезагрузить."),
        ],
        Page::Alarm => vec![
            h(|x| matches!(x, Hit::AlarmAdd), "Что напомнить", "Напиши как человеку: «через 20 минут чай», «завтра в 9 позвонить», «каждый час вода» — и нажми «Добавить». Котик сам поймёт время."),
            h(|x| matches!(x, Hit::VoiceOn), "Голосом", "Включи, зажми сочетание клавиш и скажи фразу. Распознаётся прямо на компьютере, без интернета."),
            h(|x| matches!(x, Hit::VoiceKey), "Сменить сочетание", "Если Ctrl+Alt+Пробел мешает в какой-то программе — выбери другое."),
            h(|x| matches!(x, Hit::AlarmDel(_)), "Убрать", "× удаляет таймер или напоминание из списка."),
            h(|x| matches!(x, Hit::AlarmSound), "Со звуком", "Выключи — котик будет звать молча: ярким облачком. В игре и на звонке он и так молчит."),
            h(|x| matches!(x, Hit::AlarmTry(_)), "Проба", "Посмотреть, как котик зовёт. Таймер, будильник и напоминание выглядят по-разному."),
        ],
        Page::Cat => vec![
            h(|x| matches!(x, Hit::CatPref(0)), "Звук и уведомления", "Главный выключатель: облачка и звуки котика."),
            h(|x| matches!(x, Hit::CatPref(1)), "Голос котика", "Котик мяукает вместо стандартных звуков Windows."),
            h(|x| matches!(x, Hit::CatPref(2)), "Запуск с Windows", "Включи — котик будет появляться сам после включения компьютера."),
            h(|x| matches!(x, Hit::CatPref(3)), "Все анимации", "Котик покажет всё, что умеет. Просто посмотреть."),
            h(|x| matches!(x, Hit::Upgrade(0 | 1 | 3)), "Новая версия", "Котик сам раз в день смотрит, не вышла ли новая версия, и предлагает обновиться. Ничего не ставит без твоего «да»."),
            h(|x| matches!(x, Hit::Chatty(_)), "Болтливость", "Как часто котик говорит сам. «Молчун» — только о важном."),
            h(|x| matches!(x, Hit::CitySearch), "Погода", "Напиши свой город и нажми «Найти» — котик будет подсказывать про зонт и мороз."),
            h(|x| matches!(x, Hit::BdayOn), "День рождения", "Включи и выбери дату — котик поздравит."),
        ],
        Page::Litter => vec![
            h(|x| matches!(x, Hit::Clean), "Убрать", "Удаляет временные файлы, кэш и остатки установщиков. Это мусор: Windows и программы оставляют его сами, он ничего важного не хранит. Документы, фото, игры и пароли котик не трогает."),
            h(|x| matches!(x, Hit::LitterMore), "Что убирается?", "Список: что именно удалится и сколько места освободит каждое."),
            h(|x| matches!(x, Hit::LitterEvery(_)), "По расписанию", "Котик может убирать мусор сам — раз в день или раз в неделю."),
            h(|x| matches!(x, Hit::EmptyBin), "Корзина", "Файлы, которые ты удалил. Пока они в Корзине, их можно вернуть. «Очистить» — удалить насовсем и освободить место."),
            h(|x| matches!(x, Hit::SpaceScan), "Что занимает место", "Котик найдёт самые большие папки, файлы и одинаковые копии. Сам ничего не удаляет — только показывает."),
            h(|x| matches!(x, Hit::OldFile(_)), "Давно не открывал", "Большие файлы из «Загрузок», которые ты давно не трогал. Нажми — покажу в папке. Наведи — появится «В Корзину»."),
        ],
        Page::Fleas => vec![
            h(|x| matches!(x, Hit::Inspect(_)), "Подозрительные", "Программы, которые ведут себя странно, например запускают скрипты. Это не обязательно вирус: нажми — котик покажет, кто её выпустил, и проверит Защитником."),
            h(|x| matches!(x, Hit::FleaTab(_)), "Прожорливые", "Кто сильнее всех грузит процессор, память, видеокарту, диск или сеть. Переключай вкладки."),
            h(|x| matches!(x, Hit::FleaAll), "Все программы", "Полный список того, что сейчас запущено."),
            h(|x| matches!(x, Hit::StartToggle(_)), "Автозагрузка", "Что запускается вместе с Windows. Выключи ненужное — компьютер будет включаться быстрее. Ничего не удаляется, можно включить обратно."),
            h(|x| matches!(x, Hit::StartDel(_)), "Убрать из списка", "× убирает программу из автозагрузки совсем. Если не уверен — лучше просто выключи переключателем."),
            h(|x| matches!(x, Hit::TaskToggle(_)), "Задания и службы", "То, что Windows и программы запускают по расписанию. Трогай, только если знаешь, что это."),
        ],
        Page::Ears => vec![
            h(|x| matches!(x, Hit::OutDev(_)), "Динамики и наушники", "Куда идёт звук. Нажми на устройство — звук пойдёт туда."),
            h(|x| matches!(x, Hit::InDev(_)), "Микрофон", "Какой микрофон слушать. Полоска прыгает, когда он слышит звук."),
            h(|x| matches!(x, Hit::Slider(_)), "Громкость", "Тяни ползунок. У каждой программы — своя громкость: игру можно сделать тише, а звонок громче."),
            h(|x| matches!(x, Hit::Mute(_)), "Выключить звук", "Выключает звук устройства или одной программы."),
        ],
        Page::Switch => vec![
            h(|x| matches!(x, Hit::SwOn), "Мяу-свитчер", "Набрал «ghbdtn» вместо «привет»? Нажми Tab — котик исправит раскладку."),
            h(|x| matches!(x, Hit::SwKey), "Сочетание", "Выдели текст и нажми это сочетание — котик переведёт выделенное."),
            h(|x| matches!(x, Hit::SwSkip(_)), "Исключения", "Программы, где котик не вмешивается — например, игры."),
        ],
        Page::Ai => vec![
            h(|x| matches!(x, Hit::AgentOn(_) | Hit::AgentOff(_)), "Нейросети", "Котик показывает, что делают Claude Code, Codex и Gemini CLI: думают, пишут, ждут тебя. Включи те, которыми пользуешься."),
            h(|x| matches!(x, Hit::ExtInstall(_)), "Расширение для браузера", "Чтобы котик видел ChatGPT, Claude и Gemini в браузере. Нажми — котик откроет установку и подскажет шаги."),
            h(|x| matches!(x, Hit::DblTerm(_)), "Двойной клик", "Что откроется по двойному клику на котика: терминал с проектом или Кошкин дом."),
        ],
        Page::Tips => vec![
            h(|x| matches!(x, Hit::TipScan), "Проверить", "Котик посмотрит настройки Windows и программы и найдёт, что можно улучшить."),
            h(|x| matches!(x, Hit::TipDo(_) | Hit::TipInstall(_)), "Сделать", "Применить совет. Всё возвращается кнопкой «Вернуть»."),
            h(|x| matches!(x, Hit::TipUndoAll), "Вернуть всё", "Отменить все советы разом."),
        ],
        Page::Week => vec![
            h(|x| matches!(x, Hit::WeekBack(_)), "Неделя", "Листай недели стрелками."),
            h(|x| matches!(x, Hit::WeekFacts), "Факты", "Вечерний факт дня от котика: включить или выключить."),
            h(|x| matches!(x, Hit::NewsDay(_) | Hit::NewsHour(_)), "Когда приносить газету", "День и час, когда котик приносит итог недели."),
        ],
        Page::Health => vec![
            h(|x| matches!(x, Hit::HealthScan), "Проверить ещё", "Котик проверит компьютер прямо сейчас. Сам он проверяет раз в 6 часов."),
            h(|x| matches!(x, Hit::HealthFix(_)), "Что сделать", "Кнопка у проблемы — что можно сделать прямо сейчас."),
        ],
        Page::Updates => vec![
            h(|x| matches!(x, Hit::UpdCheck), "Проверить", "Найти программы, для которых вышла новая версия."),
            h(|x| matches!(x, Hit::UpdOne(_)), "Обновить", "Обновить одну программу."),
            h(|x| matches!(x, Hit::UpdAll | Hit::UpdStop), "Обновить всё", "Всё разом. Можно работать, пока обновляется. Передумал — «Остановить»: то, что уже ставится, котик доставит, остальное отменит."),
            h(|x| matches!(x, Hit::UpdStore), "Microsoft Store", "Обновления приложений из Store — там же, в Store."),
        ],
        Page::Tg => vec![
            h(|x| matches!(x, Hit::TgTest), "Проверка", "Отправить пробное сообщение на телефон."),
            h(|x| matches!(x, Hit::TgPref(10 | 11)), "Что присылать", "Два главных выключателя: «Напоминания» — для всех, «Пульт и Claude» — управлять компьютером из чата. Внутри — подробнее."),
            h(|x| matches!(x, Hit::TgOff), "Отключить", "Отвязать бота. Подключить заново можно в любой момент."),
        ],
        Page::Eye => vec![
            h(|x| matches!(x, Hit::EyeOn), "Котоглаз", "Маленькая плашка с цифрами поверх всех окон. Ctrl+Alt+K — показать или спрятать."),
            h(|x| matches!(x, Hit::Corner(_)), "Угол", "В каком углу экрана держать плашку."),
            h(|x| matches!(x, Hit::Item(_)), "Что показывать", "Отметь цифры, которые нужны."),
        ],
        Page::Player => vec![
            h(|x| matches!(x, Hit::PlPlace(_)), "Где стоит", "Слева, правее значков, рядом с котиком — или перетащи плашку мышью прямо на панели."),
            h(|x| matches!(x, Hit::PlStyle(_)), "Стиль", "Пять видов плашки. Нажми на понравившийся — плашка сразу поменяется."),
            h(|x| matches!(x, Hit::PlWheel(_)), "Колесо", "Что меняет колесо мыши над плашкой: громкость программы, которая играет, или всего компьютера."),
            h(|x| matches!(x, Hit::PlViz(_)), "Визуализатор", "Полоски, спектр или волна между названием и кнопками. Работает, только пока играет музыка."),
            h(|x| matches!(x, Hit::PlVizColor(_)), "Цвет", "«Из обложки» — главный цвет обложки песни, своя краска для каждой песни."),
            h(|x| matches!(x, Hit::PlQuiet(_)), "Тишина", "Когда прятать плашку, если ничего не играет. Заиграет музыка — она появится сама."),
        ],
        Page::Shop => vec![
            h(|x| matches!(x, Hit::ShopTag(_)), "Разделы", "Игрушки по темам. «Включённые» — то, что уже работает."),
            h(|x| matches!(x, Hit::Shelf(..)), "Включить", "Переключатель включает игрушку — у неё появится свой раздел слева. Выключенная игрушка не работает и не тратит ресурсы."),
        ],
        Page::Prefs => vec![
            h(|x| matches!(x, Hit::Theme(_)), "Тема", "Светлая, тёмная или как в Windows."),
            h(|x| matches!(x, Hit::Accent(_)), "Цвет", "Цвет кнопок, переключателей и выделения."),
            h(|x| matches!(x, Hit::SecMove(..)), "Порядок разделов", "Стрелки двигают раздел вверх или вниз в списке слева. × выключает игрушку — вернуть можно в Магазине."),
        ],
        Page::Tools => vec![
            h(|x| matches!(x, Hit::ToolOn(_)), "Включить", "Каждый помощник включается отдельно. Выключенный не работает и ничего не тратит."),
            h(|x| matches!(x, Hit::ToolKey(_)), "Сочетание клавиш", "Нажми и затем новое сочетание — если старое мешает в какой-то программе."),
            h(|x| matches!(x, Hit::Pin(_)), "В меню котика", "Закрепить: правый клик по котику — и помощник сразу там."),
        ],
    }
}

impl Home {
    /// Где на экране цель шага.
    fn tour_rect(&self, at: &At) -> Option<(i32, i32, i32, i32)> {
        match at {
            At::Hit(f) => self.hits.iter().find(|r| f(&r.4)).map(|r| (r.0, r.1, r.2, r.3)),
            At::Mark(n) => self.marks.iter().find(|r| r.0 == *n).map(|r| (r.1, r.2, r.3, r.4)),
        }
    }

    /// Сколько шагов сейчас видно (для «Далее» на последнем).
    pub(in crate::home) fn tour_len(&self) -> usize {
        steps(self.page).iter().filter(|s| self.tour_rect(&s.at).is_some()).count()
    }

    /// Рисует подсказку поверх всего. Возвращает true, если надо прокрутить к цели и перерисовать.
    pub(in crate::home) fn draw_tour(&mut self, c: &mut Canvas) -> bool {
        let Some(i) = self.tour else { return false };
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        // только шаги, цель которых сейчас есть на странице
        let all = steps(self.page);
        let live: Vec<(&Step, (i32, i32, i32, i32))> = all.iter().filter_map(|s| self.tour_rect(&s.at).map(|r| (s, r))).collect();
        if live.is_empty() {
            self.tour = None;
            return false;
        }
        let i = i.min(live.len() - 1);
        self.tour = Some(i);
        let (step, (tx, ty, tw, th)) = live[i];
        let (w, h) = (c.w, c.h);

        // цель за краем окна — прокручиваем к ней
        if ty < p(12) || ty + th > h - p(12) {
            let want = (self.scroll + ty - p(120)).clamp(0, (self.content_h - h).max(0));
            if want != self.scroll {
                self.scroll = want;
                return true;
            }
        }

        // затемнение с окошком вокруг цели
        let dim = 0x8C10_0804;
        let g = p(6);
        let (hx, hy, hw, hh) = (tx - g, ty - g, tw + 2 * g, th + 2 * g);
        c.fill_rect(0, 0, w, hy.max(0), dim);
        c.fill_rect(0, hy + hh, w, (h - hy - hh).max(0), dim);
        c.fill_rect(0, hy.max(0), hx.max(0), hh, dim);
        c.fill_rect(hx + hw, hy.max(0), (w - hx - hw).max(0), hh, dim);
        super::tgsetup::ring(c, hx, hy, hw, hh, p(10) as f32, p(3), self.pal.accent);
        let (px_, py_) = ((hx + hw - p(4)) as f32, (hy + hh) as f32);
        c.ellipse(px_, py_, p(15) as f32, p(15) as f32, 0xFFFF_FFFF);
        c.paw(px_, py_ + p(1) as f32, p(20) as f32, self.pal.accent);

        // облачко с объяснением
        let pad = p(16);
        let bw = p(360);
        let tw_ = bw - 2 * pad;
        let body = para_h(step.text, self.fonts.small, tw_);
        let bh = pad + p(18) + p(24) + body + p(16) + p(32) + pad;
        let left = p(SIDE) + p(16);
        let bx = tx.clamp(left, (w - bw - p(16)).max(left));
        let by = if hy + hh + p(22) + bh < h {
            hy + hh + p(22)
        } else if hy - p(16) - bh > 0 {
            hy - p(16) - bh
        } else {
            (h - bh) / 2
        };
        self.hits.push((0, 0, w, h, Hit::TourBlock));
        c.round_rect(bx - 1, by - 1, bw + 2, bh + 2, p(13) as f32, self.pal.accent);
        c.round_rect(bx, by, bw, bh, p(12) as f32, self.pal.card);
        let n = live.len();
        text(c, &format!("Подсказка · {} из {n}", i + 1), self.fonts.small, bx + pad, by + pad, self.pal.sub);
        let close = self.hit(bx + bw - p(40), by + p(8), p(32), p(32), Hit::TourClose);
        if close {
            c.round_rect(bx + bw - p(40), by + p(8), p(32), p(32), p(8) as f32, self.pal.hover);
        }
        text_c(c, "×", self.fonts.head, bx + bw - p(24), by + p(24), if close { self.pal.text } else { self.pal.sub });
        text(c, step.title, self.fonts.bold, bx + pad, by + pad + p(20), self.pal.text);
        para(c, step.text, self.fonts.small, bx + pad, by + pad + p(44), tw_, self.pal.text);
        let ry = by + bh - pad - p(32);
        let last = i + 1 == n;
        self.button(c, bx + bw - pad - p(120), ry, p(120), p(32), if last { "Понятно" } else { "Далее →" }, true, Hit::TourNext);
        if i > 0 {
            self.button(c, bx + bw - pad - p(120) - p(8) - p(100), ry, p(100), p(32), "← Назад", false, Hit::TourBack);
        }
        false
    }

    /// Круглая кнопка «?» в шапке.
    pub(in crate::home) fn help_button(&mut self, c: &mut Canvas, x: i32, y: i32) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let s = p(40);
        let hot = self.hit(x, y, s, s, Hit::Help);
        let (bg, fg) = if hot { (self.pal.accent_soft, self.pal.accent) } else { (self.pal.track, self.pal.sub) };
        c.ellipse((x + s / 2) as f32, (y + s / 2) as f32, s as f32 / 2.0, s as f32 / 2.0, bg);
        text_c(c, "?", self.fonts.mid, x + s / 2, y + s / 2, fg);
        if hot {
            self.tip = Some((x + s, y + s + p(6), "Что тут что — подсказка по этой странице".into()));
        }
    }
}
