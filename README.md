# WZRead

An open-source, cross-platform application for reading comics, manga, and novels, as well as watching anime, all in one place.

Built with **Tauri, Rust, and React**, WZRead is designed to be fast, lightweight, and easy to use. It supports multiple extension formats, including **Aidoku, Paperback, CJS, and Tachiyomi**, giving you the flexibility to connect to different content sources.

## Compatibility runtime prototype

WZRead also includes a bounded compatibility runtime in `wzsource` for DEX/APK and Java/JAR execution without a JVM process. It supports AMQX/Aidoku packages and compatibility repository indexes, with WZRead-routed HTTP and app-shaped results. The Suwayomi sidecar bridge has been removed. See the [compatibility runtime guide](docs/wzcompat-runtime.md) for supported subsets, mobile limits, tests, and current IReader/Kotlin limitations.

## Features

### Global Features

| Feature | Description |
|---|---|
| **One Host, Multiple Devices** | Turn your Windows PC or Linux laptop into a local host and access WZRead through a browser on your phone, tablet, or other compatible device. Enable network access to generate a local link that devices on your network can open. Your extensions run on the host, so you don't need to install them on every device. |
| **Multiple Profiles** | Create and manage multiple accounts within the same application, allowing you to keep your profiles and their respective data separate. |
| **Multiple Sources** | Keep multiple content sources active simultaneously and switch between them whenever you like. Explore different sources without being restricted to a single extension. |
| **All Your Content in One Place** | Read manga, comics, and novels, or watch anime, all from one application. No need to juggle multiple apps for different types of content. |
| **Automatic Local Synchronization** | Changes made on connected devices can synchronize with your host, helping keep your content and reading activity up to date. On Android, some source-related synchronization may require manual action through **Settings → Sources**. |
| **Offline Support** | Access locally available content and data without an internet connection, provided the necessary files and resources are already available. |

### Comics and Manga

| Feature | Description |
|---|---|
| **Multiple Reading Modes** | Choose between left-to-right (LTR), right-to-left (RTL), long-strip reading with adjustable gaps, and paginated display. |
| **Touch-Friendly Scrolling** | Navigate chapters naturally with touch gestures on supported devices. |
| **Automatic Chapter Loading** | Continue reading as the next chapter loads automatically, reducing interruptions to your reading experience. |
| **Chapter Preloading** | Preload upcoming content to help reduce waiting times, especially on mobile devices. |
| **Color Filters** | Customize the appearance of pages with Sepia, Inverted, Grayscale, and Bluescale filters. |

### Novels and Text-to-Speech

| Feature | Description |
|---|---|
| **Automatic Translation** | Translate individual paragraphs or larger portions of text to make reading content in other languages easier. |
| **Text-to-Speech** | Listen to your novels using the browser's built-in speech synthesis API or compatible custom services, including ElevenLabs and Fish Audio. |
| **Synchronized Narration** | Keep narration and on-screen text in sync, making it easier to follow along while listening. |
| **Reading Ruler** | Dim surrounding content to highlight the paragraph currently being read, helping you stay focused. |
| **Automatic Scrolling** | Automatically follow the current paragraph as narration progresses, keeping the text in view without requiring constant manual scrolling. |

### Personalization

| Feature | Description |
|---|---|
| **Custom Fonts** | Use your own fonts to personalize the reading experience. |
| **Custom Themes** | Adjust the app's appearance through the available theme settings. |
| **Flexible Reading Experience** | Combine supported reading modes, visual filters, fonts, and themes to create an environment that suits your preferences. |

## Disclaimer

WZRead does not host, store, or distribute third-party content through its developers. Content sources are provided through third-party extensions, and their availability and behavior depend on the respective extensions and services.

Users are responsible for the extensions they install and how they access and use third-party content. Please respect applicable laws, copyright regulations, and the terms of service of the websites and services you use.