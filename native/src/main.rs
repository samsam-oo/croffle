//! Desktop entry point of the croffle app shell.

// Release builds on Windows open no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    croffle_native_lib::run();
}
