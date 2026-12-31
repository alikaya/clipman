# ClipMan — Linux Clipboard Manager

A clipboard manager that opens as a floating bar at the bottom of the screen with a horizontal card list.


## Features

- Runs in the background via a **tray icon** — there is no always-visible bar
- The floating clipboard bar toggles open/closed with a **left click on the tray** or the **SIGUSR1 signal**
- **Tray right-click menu**: Show, Clear, Quit
- **Horizontally scrollable** card list
- Clicking a card copies its content to the clipboard and closes the bar
- The bar closes with the **ESC** key
- Supports text, URLs, images, and file paths
- History is stored in a JSON file (preserved across restarts)
- **Theme support**: colors, fonts, and border-radius can be changed via config.json
- Light and Dark theme examples included

## Dependencies

### System Packages (Debian/Ubuntu)

```bash
sudo apt install \
  libgtk-3-dev \
  libgtk-layer-shell-dev \
  xclip \
  wl-clipboard
```

### Arch Linux

```bash
sudo pacman -S gtk3 gtk-layer-shell xclip wl-clipboard
```

### Fedora

```bash
sudo dnf install gtk3-devel gtk-layer-shell-devel xclip wl-clipboard
```

## Building

```bash
cargo build --release
```

Executable: `target/release/clipman`

## Usage

```bash
# Run directly
./target/release/clipman

# Or install system-wide
sudo cp target/release/clipman /usr/local/bin/
clipman
```

### Setting Up a Keyboard Shortcut

ClipMan can be toggled with the `SIGUSR1` signal. Bind the following command to **Super+V** in your desktop environment:

```bash
pkill -USR1 clipman
```

#### GNOME
```bash
# Add it from the Custom Shortcuts settings
# Command: pkill -USR1 clipman
# Shortcut: Super+V
```

#### Sway / Hyprland
```
# sway config:
bindsym $mod+v exec pkill -USR1 clipman

# hyprland config:
bind = SUPER, V, exec, pkill -USR1 clipman
```

#### KDE
Can be added under System Settings → Shortcuts → Custom Shortcuts.

## Configuration

Config file: `~/.config/clipman/config.json`

```bash
# Copy the example config
mkdir -p ~/.config/clipman
cp config.example.json ~/.config/clipman/config.json

# Or for the dark theme
cp config.dark.json ~/.config/clipman/config.json
```

### Theme Fields

| Field | Description |
|------|----------|
| `bar_bg` | Bar background color |
| `card_bg` | Card background color |
| `card_hover_bg` | Card hover color |
| `text_primary` | Primary text color |
| `text_secondary` | Secondary text / timestamp label color |
| `close_bg` | Close button background |
| `close_hover_bg` | Close button hover color |
| `border_color` | Card border color |
| `border_radius` | Corner roundness (px) |
| `font_family` | Font family |
| `accent` | Selected card, active filter, status dot |
| `text_color` | Text card tint and icon |
| `link_color` | Link card tint and icon |
| `code_color` | Code card tint, icon and keywords |
| `file_color` | File card tint and icon |

`width_percent` (top level, default `90`) sets how much of the monitor's width the panel covers, from 30 to 100.

Color and width changes in `config.json` apply the next time the panel opens.

## Data Directory

History and images: `~/.local/share/clipman/`

```
~/.local/share/clipman/
├── history.json    # Clipboard history
└── images/         # Copied images
```

## Autostart

### systemd user service

```bash
mkdir -p ~/.config/systemd/user

cat > ~/.config/systemd/user/clipman.service << 'EOF'
[Unit]
Description=ClipMan Clipboard Manager
After=graphical-session.target

[Service]
ExecStart=/usr/local/bin/clipman
Restart=on-failure
RestartSec=3

[Install]
WantedBy=graphical-session.target
EOF

systemctl --user enable --now clipman.service
```

## Notes

- The application is optimized for **Wayland** (gtk-layer-shell)
- `xclip` is used on X11, while `wl-clipboard` is preferred on Wayland
- GTK StatusIcon is used for the tray icon (`libappindicator` may be required on some desktop environments)

## License

MIT
