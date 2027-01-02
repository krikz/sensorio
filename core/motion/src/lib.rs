//! Датчики движения на теле: поза, повороты и что подсказать.
//!
//! Одно ядро на все стороны: на датчике оно считает ориентацию и собирает пакет, на телефоне — разбирает пакеты, меряет
//! углы и решает, что сказать в наушник. Без `std` и без кучи.
#![no_std]

pub mod air;
pub mod balance;
pub mod battery;
pub mod body;
pub mod clock;
pub mod coach;
pub mod fusion;
pub mod height;
pub mod kind;
pub mod math;
pub mod packet;
pub mod rough;
pub mod sky;
pub mod snow;
pub mod sway;
pub mod trainer;
pub mod turns;
