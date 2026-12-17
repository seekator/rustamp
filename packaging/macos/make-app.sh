#!/bin/sh
# Build Rustamp and wrap it as ~/Applications/Rustamp.app (ad-hoc signed).
# Needs: rustup (Homebrew keg), ffmpeg/ffprobe from Homebrew for video.
set -e
cd "$(dirname "$0")/../.."
PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH" cargo build --release
A="$HOME/Applications/Rustamp.app/Contents"
mkdir -p "$A/MacOS"
cp target/release/rustamp "$A/MacOS/rustamp-bin"
cat > "$A/MacOS/Rustamp" <<'SH'
#!/bin/sh
# Finder-launched apps get a bare PATH; Rustamp runs ffmpeg/ffprobe for video.
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"
exec "$(dirname "$0")/rustamp-bin" "$@"
SH
chmod +x "$A/MacOS/Rustamp"
cp packaging/macos/Info.plist "$A/Info.plist"
codesign -s - --force --deep "$HOME/Applications/Rustamp.app"
echo "Built $HOME/Applications/Rustamp.app"
