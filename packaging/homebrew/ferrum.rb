cask "ferrum" do
  arch arm: "aarch64", intel: "x86_64"

  version "{{version}}"
  sha256 arm:   "{{sha256 macos-aarch64.dmg}}",
         intel: "{{sha256 macos-x86_64.dmg}}"

  url "https://github.com/Juandiazcar/ferrum/releases/download/v#{version}/ferrum-#{version}-macos-#{arch}.dmg"
  name "Ferrum"
  desc "Terminal emulator that groups sessions by project"
  homepage "https://github.com/Juandiazcar/ferrum"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :monterey"

  app "Ferrum.app"
  binary "#{appdir}/Ferrum.app/Contents/MacOS/ferrum"

  caveats <<~EOS
    Ferrum is not signed with an Apple Developer ID yet. If macOS refuses to open it:
      xattr -d com.apple.quarantine "#{appdir}/Ferrum.app"
  EOS
end
