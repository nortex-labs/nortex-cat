//! Страницы Кошкина дома: у каждой свой `impl Home`.

mod meter;
mod ears;
mod fleas;
mod litter;
mod alarm;
mod switch;
mod telegram;
mod tgsetup;
mod tips;
mod updates;
mod cat;
mod eye;
mod shop;
mod ai;
mod health;
mod week;
mod tools;
mod player;
mod space;
pub(in crate::home) mod help;
mod prefs;
pub(in crate::home) use prefs::{moved, section_order};
pub(in crate::home) use space::space_path;
pub(in crate::home) use ai::toggle_agent;
pub(in crate::home) use alarm::ALARM_EXAMPLES;
