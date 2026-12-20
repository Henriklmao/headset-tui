#!/bin/bash
# Add the headset-tui module to the current user's Waybar config.
set -euo pipefail

if [ "$(id -u)" -eq 0 ]; then
    echo "Refusing to run as root: the Waybar config belongs to a normal user." >&2
    echo "Run 'headset-tui --install-waybar-config' as your user instead." >&2
    exit 1
fi

if [ -x /usr/bin/headset-tui ]; then
    exec /usr/bin/headset-tui --install-waybar-config "$@"
fi

if command -v headset-tui >/dev/null 2>&1; then
    exec headset-tui --install-waybar-config "$@"
fi

echo "headset-tui was not found; install it first or run it from a build." >&2
exit 1
