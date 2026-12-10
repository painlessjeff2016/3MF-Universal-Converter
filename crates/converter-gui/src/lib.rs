pub mod inspect;
pub mod selftest;
pub mod state;
pub mod ui;
pub mod worker;

pub const APP: &str = "3MF Universal Converter";
pub const ICON: &[u8] = include_bytes!("../../../assets/universal-icon.png");
