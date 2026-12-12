// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#[tokio::main]
async fn main() {
    qomicex_backend::run_server().await
}
