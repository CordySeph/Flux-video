# 🎬 Flux Video Player

Flux Video is a high-performance, open-source video player built entirely in **Rust**. It focuses on simplicity, broad codec support (via GStreamer), and specialized features for anime viewers, such as automated intro skipping.

## ✨ Features

- **Rust-Powered:** Fast, memory-safe, and modern.
- **Universal Codecs:** Built on GStreamer to support almost any video format (MP4, MKV, AVI, etc.).
- **Simple GUI:** A clean interface built with Slint.
- **AniSkip Integration:** Automatically detects and offers to skip anime openings and endings using the AniSkip API.

## 🛠 Prerequisites

Before running the project, ensure you have the following installed:

1.  **Rust & Cargo:**
    ```bash
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
    ```
2.  **Homebrew (on macOS):**
    ```bash
    /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
    ```
3.  **GStreamer Dependencies:**
    ```bash
    brew install gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad gst-plugins-ugly gst-libav pkg-config
    ```

## 🚀 How to Run

1.  **Clone the repository:**
    ```bash
    git clone https://github.com/your-username/Flux-video.git
    cd Flux-video
    ```
2.  **Run the application:**
    ```bash
    cargo run
    ```

## 📖 Usage Guide

-   **Opening a Video:** Click the **"Open"** button to select a video file from your computer.
-   **Playback Control:** Use the **"Play/Pause"** button or the **Spacebar** (planned) to control playback.
-   **Seeking:** Drag the slider at the bottom to jump to a specific time.
-   **Skip Intro:** When watching an anime, a **"Skip Intro"** button will appear on the screen during the opening song. Click it to jump straight to the start of the episode.

## 🚧 Project Status: Phase 1 (Foundation)

The project is currently in early development.
- [x] Basic GUI with Slint
- [x] GStreamer Video Engine Integration
- [ ] Real file playback (Coming next)
- [ ] AniSkip API Integration (Coming next)
- [ ] Keyboard shortcuts and UI Polish

## 🤝 Contributing

This is an open-source project. Feel free to open issues or submit pull requests!

---
Developed with ❤️ using Rust and Slint.
