// Builds the installer that goes on the Releases page: npm run release
import { execSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { homedir, userInfo } from "node:os";

const env = {
  ...process.env,
  // Where the app looks for newer versions.
  SHOKA_RELEASE_REPO: "SoraPlays1/Shoka",
  // Only for testing.
  SHOKA_ANILIST_STAND_IN: undefined,
  SHOKA_DISCORD_STAND_IN: undefined,
  SHOKA_RELEASE_STAND_IN: undefined,
  // Rust leaves this computer's folders out by itself (trim-paths in Cargo.toml), but C code needs telling.
  CFLAGS: `/d1trimfile:${homedir()}\\`,
};
execSync("npx tauri build", { env, stdio: "inherit" });

const name = userInfo().username.toLowerCase();
if (readFileSync("target/release/shoka.exe").toString("latin1").toLowerCase().includes(`users\\${name}`)) {
  console.error("The program still contains the name of your user folder. Don't publish it.");
  process.exit(1);
}
console.log("Ready to publish.");
