#![cfg_attr(feature = "axstd", no_std)]
#![cfg_attr(feature = "axstd", no_main)]

#[cfg(feature = "axstd")]
use axstd::println;

#[cfg_attr(feature = "axstd", no_mangle)]
fn main() {
    // ANSI SGR 序列：1 = 粗体，32 = 绿色，0 = 复位。
    println!("\x1b[1;32m[WithColor]: Hello, Arceos!\x1b[0m");
}
