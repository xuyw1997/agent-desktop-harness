cask "adh" do
  version "0.1.0"
  sha256 "REPLACE_WITH_SHA256"

  url "https://github.com/adh-dev/adh/releases/download/v#{version}/ADH-#{version}-macos-universal.dmg"
  name "ADH"
  desc "Agent desktop computer use CLI, MCP server, and Robot Framework bridge"
  homepage "https://github.com/adh-dev/adh"

  app "ADH.app"
  binary "#{appdir}/ADH.app/Contents/MacOS/adh", target: "adh"

  zap trash: [
    "~/Library/Application Support/ADH",
    "~/Library/Caches/dev.adh.agent",
    "~/Library/Logs/ADH",
    "~/.adh",
  ]

  caveats <<~EOS
    Before the first GUI task, run:
      adh grant
      adh doctor
  EOS
end

