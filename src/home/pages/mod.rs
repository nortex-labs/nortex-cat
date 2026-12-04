//! Страницы Кошкина дома: у каждой свой `impl Home`.

mod meter;
mod ears;
mod fleas;
mod litter;
mod alarm;
mod switch;
mod telegram;
mod tips;
mod updates;
mod cat;
mod eye;
mod shop;
mod ai;
mod health;
mod week;
pub(in crate::home) use ai::toggle_agent;
