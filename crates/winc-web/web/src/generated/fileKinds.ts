// Auto-generated from crates/winc-theme/src/kinds.rs — do not edit by hand.
// Run: node crates/winc-web/scripts/sync-winc-theme.mjs

export type FileGlyph =
  | "Code" | "Text" | "Data" | "Shell" | "Image" | "Archive"
  | "Audio" | "Video" | "Font" | "Binary" | "Lock" | "Json"
  | "Config" | "Markdown" | "Docker" | "Git" | "License" | "Info"
  | "Key" | "Package" | "Table" | "Database" | "Letters" | "Java"
  | "Zig" | "Project" | "Plain";

export type KindEntry = [glyph: FileGlyph, dark: string, light: string, label?: string];

const WHOLE: Record<string, KindEntry> = {
  "dockerfile": [
    "Docker",
    "#5aa9e6",
    "#1d63b8"
  ],
  "containerfile": [
    "Docker",
    "#5aa9e6",
    "#1d63b8"
  ],
  ".dockerignore": [
    "Docker",
    "#5aa9e6",
    "#1d63b8"
  ],
  ".gitignore": [
    "Git",
    "#f0806a",
    "#c4442e"
  ],
  ".gitattributes": [
    "Git",
    "#f0806a",
    "#c4442e"
  ],
  ".gitmodules": [
    "Git",
    "#f0806a",
    "#c4442e"
  ],
  ".gitkeep": [
    "Git",
    "#f0806a",
    "#c4442e"
  ],
  ".gitconfig": [
    "Git",
    "#f0806a",
    "#c4442e"
  ],
  ".mailmap": [
    "Git",
    "#f0806a",
    "#c4442e"
  ],
  ".git-blame-ignore-revs": [
    "Git",
    "#f0806a",
    "#c4442e"
  ],
  "package-lock.json": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "npm-shrinkwrap.json": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "pnpm-lock.yaml": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "yarn.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "bun.lockb": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "bun.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "deno.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "cargo.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "poetry.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "pdm.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "pipfile.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "pixi.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "composer.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "gemfile.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "podfile.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "package.resolved": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "cartfile.resolved": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "pubspec.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "mix.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "rebar.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "shard.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "go.sum": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "go.work.sum": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "flake.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "uv.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "gradle.lockfile": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "packages.lock.json": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "conan.lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "manifest.toml": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  ".terraform.lock.hcl": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "package.json": [
    "Package",
    "#e57373",
    "#c03a3a"
  ],
  "deno.json": [
    "Package",
    "#9aa0aa",
    "#5f6570"
  ],
  "deno.jsonc": [
    "Package",
    "#9aa0aa",
    "#5f6570"
  ],
  "cargo.toml": [
    "Package",
    "#e79a6c",
    "#b4551e"
  ],
  "go.mod": [
    "Package",
    "#6cc4dc",
    "#1c7f99"
  ],
  "go.work": [
    "Package",
    "#6cc4dc",
    "#1c7f99"
  ],
  "composer.json": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "gemfile": [
    "Package",
    "#e57373",
    "#b23a3a"
  ],
  "podfile": [
    "Package",
    "#e57373",
    "#b23a3a"
  ],
  "package.swift": [
    "Package",
    "#f0845e",
    "#c4441e"
  ],
  "cartfile": [
    "Package",
    "#f0845e",
    "#c4441e"
  ],
  "pubspec.yaml": [
    "Package",
    "#5cb8e6",
    "#1a78a8"
  ],
  "mix.exs": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "rebar.config": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "dune-project": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "build.sbt": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "project.toml": [
    "Package",
    "#7fa8d8",
    "#3b6aa0"
  ],
  "build.zig.zon": [
    "Package",
    "#e0bd6a",
    "#93700f"
  ],
  "shard.yml": [
    "Package",
    "#e0bd6a",
    "#93700f"
  ],
  "conanfile.txt": [
    "Package",
    "#8fa6d6",
    "#4a65a0"
  ],
  "conanfile.py": [
    "Package",
    "#8fa6d6",
    "#4a65a0"
  ],
  "vcpkg.json": [
    "Package",
    "#8fa6d6",
    "#4a65a0"
  ],
  "build.gradle": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "build.gradle.kts": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "settings.gradle": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "settings.gradle.kts": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "pom.xml": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "makefile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "gnumakefile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "justfile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "rakefile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "vagrantfile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "brewfile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "procfile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "jenkinsfile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "cmakelists.txt": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "meson.build": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "meson_options.txt": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "build": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "build.bazel": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "workspace": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "workspace.bazel": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "module.bazel": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "buck": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "sconstruct": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "sconscript": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "dune": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "configure": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "gradlew": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "mvnw": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "tiltfile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  "earthfile": [
    "Shell",
    "#8ccb84",
    "#3d7f35"
  ],
  ".python-version": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  ".node-version": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  ".ruby-version": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  ".java-version": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  ".go-version": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  ".terraform-version": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  ".tool-versions": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "rust-toolchain": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "authors": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "changelog": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "contributing": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "changes": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "history": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "codeowners": [
    "Data",
    "#9aa0aa",
    "#5f6570"
  ],
  "owners": [
    "Data",
    "#9aa0aa",
    "#5f6570"
  ]
};

const EXT: Record<string, KindEntry> = {
  "py": [
    "Letters",
    "#6ca6e0",
    "#2f6fb0",
    "PY"
  ],
  "pyi": [
    "Letters",
    "#6ca6e0",
    "#2f6fb0",
    "PY"
  ],
  "pyw": [
    "Letters",
    "#6ca6e0",
    "#2f6fb0",
    "PY"
  ],
  "pyx": [
    "Letters",
    "#6ca6e0",
    "#2f6fb0",
    "PY"
  ],
  "ipynb": [
    "Letters",
    "#6ca6e0",
    "#2f6fb0",
    "PY"
  ],
  "rs": [
    "Letters",
    "#e79a6c",
    "#b4551e",
    "RS"
  ],
  "js": [
    "Letters",
    "#e6c35c",
    "#9a7a0e",
    "JS"
  ],
  "mjs": [
    "Letters",
    "#e6c35c",
    "#9a7a0e",
    "JS"
  ],
  "cjs": [
    "Letters",
    "#e6c35c",
    "#9a7a0e",
    "JS"
  ],
  "jsx": [
    "Letters",
    "#61d0ec",
    "#0e8aa8",
    "JS"
  ],
  "ts": [
    "Letters",
    "#6c9fe0",
    "#2d62b0",
    "TS"
  ],
  "mts": [
    "Letters",
    "#6c9fe0",
    "#2d62b0",
    "TS"
  ],
  "cts": [
    "Letters",
    "#6c9fe0",
    "#2d62b0",
    "TS"
  ],
  "tsx": [
    "Letters",
    "#61d0ec",
    "#0e8aa8",
    "TS"
  ],
  "ets": [
    "Letters",
    "#6c9fe0",
    "#2d62b0",
    "ETS"
  ],
  "wxs": [
    "Code",
    "#e6c35c",
    "#9a7a0e"
  ],
  "go": [
    "Letters",
    "#6cc4dc",
    "#1c7f99",
    "GO"
  ],
  "java": [
    "Java",
    "#e08c5a",
    "#a9521d"
  ],
  "kt": [
    "Letters",
    "#b38be6",
    "#7246b5",
    "KT"
  ],
  "kts": [
    "Letters",
    "#b38be6",
    "#7246b5",
    "KT"
  ],
  "scala": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "sc": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "groovy": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "gradle": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "swift": [
    "Letters",
    "#f0845e",
    "#c4441e",
    "SW"
  ],
  "c": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C"
  ],
  "h": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C"
  ],
  "c3": [
    "Letters",
    "#8f97f0",
    "#4a54c8",
    "C3"
  ],
  "c3i": [
    "Letters",
    "#8f97f0",
    "#4a54c8",
    "C3"
  ],
  "cpp": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "cc": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "hpp": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "cxx": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "hh": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "hxx": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "ino": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "cu": [
    "Letters",
    "#8fa6d6",
    "#4a65a0",
    "C++"
  ],
  "m": [
    "Code",
    "#8fa6d6",
    "#4a65a0"
  ],
  "mm": [
    "Code",
    "#8fa6d6",
    "#4a65a0"
  ],
  "cs": [
    "Letters",
    "#9b8be0",
    "#5a47b0",
    "C#"
  ],
  "csx": [
    "Letters",
    "#9b8be0",
    "#5a47b0",
    "C#"
  ],
  "fs": [
    "Code",
    "#9b8be0",
    "#5a47b0"
  ],
  "fsx": [
    "Code",
    "#9b8be0",
    "#5a47b0"
  ],
  "vb": [
    "Code",
    "#9b8be0",
    "#5a47b0"
  ],
  "html": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "htm": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xhtml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "vue": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "svelte": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "astro": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "wxml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "hbs": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "handlebars": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "mustache": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "ejs": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "pug": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "jade": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "njk": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "nunjucks": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "liquid": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "twig": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "j2": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "jinja": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "jinja2": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "haml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "slim": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "tmpl": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "tpl": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "gohtml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "cshtml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "razor": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xsd": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xsl": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xslt": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "plist": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "props": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "targets": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xib": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "storyboard": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "wsdl": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xaml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "axaml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "rss": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "atom": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "kml": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "gpx": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "manifest": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xcscheme": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "xcworkspacedata": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "sln": [
    "Package",
    "#9b8be0",
    "#5a47b0"
  ],
  "csproj": [
    "Package",
    "#9b8be0",
    "#5a47b0"
  ],
  "fsproj": [
    "Package",
    "#9b8be0",
    "#5a47b0"
  ],
  "vbproj": [
    "Package",
    "#9b8be0",
    "#5a47b0"
  ],
  "nuspec": [
    "Package",
    "#9b8be0",
    "#5a47b0"
  ],
  "pbxproj": [
    "Package",
    "#f0845e",
    "#c4441e"
  ],
  "podspec": [
    "Package",
    "#e57373",
    "#b23a3a"
  ],
  "cabal": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "opam": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "nimble": [
    "Package",
    "#b38be6",
    "#7246b5"
  ],
  "css": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "scss": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "less": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "sass": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "styl": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "pcss": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "wxss": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "sql": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "psql": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "mysql": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "pgsql": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "prisma": [
    "Code",
    "#e38ac0",
    "#a83e7f"
  ],
  "graphql": [
    "Code",
    "#e38ac0",
    "#a83e7f"
  ],
  "gql": [
    "Code",
    "#e38ac0",
    "#a83e7f"
  ],
  "rb": [
    "Letters",
    "#e57373",
    "#b23a3a",
    "RB"
  ],
  "erb": [
    "Letters",
    "#e57373",
    "#b23a3a",
    "RB"
  ],
  "rake": [
    "Letters",
    "#e57373",
    "#b23a3a",
    "RB"
  ],
  "gemspec": [
    "Letters",
    "#e57373",
    "#b23a3a",
    "RB"
  ],
  "php": [
    "Code",
    "#8f9bd8",
    "#4d5aa0"
  ],
  "phtml": [
    "Code",
    "#8f9bd8",
    "#4d5aa0"
  ],
  "lua": [
    "Code",
    "#6c8fe0",
    "#2a4fb0"
  ],
  "luau": [
    "Code",
    "#6c8fe0",
    "#2a4fb0"
  ],
  "dart": [
    "Code",
    "#5cb8e6",
    "#1a78a8"
  ],
  "r": [
    "Code",
    "#7fa8d8",
    "#3b6aa0"
  ],
  "rmd": [
    "Code",
    "#7fa8d8",
    "#3b6aa0"
  ],
  "jl": [
    "Code",
    "#7fa8d8",
    "#3b6aa0"
  ],
  "ex": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "exs": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "heex": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "erl": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "hrl": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "gleam": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "hs": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "lhs": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "elm": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "purs": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "ml": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "mli": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "re": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "res": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "clj": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "cljs": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "cljc": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "edn": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "lisp": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "el": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "scm": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "rkt": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "zig": [
    "Zig",
    "#f7a41d",
    "#c4770b"
  ],
  "jai": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "nim": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "odin": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "d": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "di": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "cj": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "pl": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "pm": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "tcl": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "awk": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "sed": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "proto": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "thrift": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "capnp": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "fbs": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "tf": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "tfvars": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "hcl": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "nix": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "dhall": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "bicep": [
    "Code",
    "#b38be6",
    "#7246b5"
  ],
  "vim": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "vimrc": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "wgsl": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "glsl": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "hlsl": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "metal": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "frag": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "vert": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "shader": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "asm": [
    "Code",
    "#9aa0aa",
    "#5f6570"
  ],
  "s": [
    "Code",
    "#9aa0aa",
    "#5f6570"
  ],
  "sol": [
    "Code",
    "#9aa0aa",
    "#5f6570"
  ],
  "move": [
    "Code",
    "#9aa0aa",
    "#5f6570"
  ],
  "cairo": [
    "Code",
    "#9aa0aa",
    "#5f6570"
  ],
  "f": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "for": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "f77": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "f90": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "f95": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "f03": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "f08": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "cob": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "cbl": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "cpy": [
    "Code",
    "#72a8e0",
    "#2f68a8"
  ],
  "pas": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "pp": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "dpr": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "lpr": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "cr": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "coffee": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "litcoffee": [
    "Code",
    "#e0bd6a",
    "#93700f"
  ],
  "ada": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "adb": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "ads": [
    "Code",
    "#7cc38a",
    "#2e8540"
  ],
  "hx": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "nv": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "nvm": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "nvc": [
    "Code",
    "#e68c66",
    "#b04f24"
  ],
  "mmd": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "mermaid": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "puml": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "plantuml": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "dot": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "gv": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "d2": [
    "Code",
    "#5cc6b8",
    "#16806f"
  ],
  "ps1": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "psm1": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "psd1": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "bat": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "cmd": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "vbs": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "vbe": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "wsf": [
    "Shell",
    "#72a8e0",
    "#2f68a8"
  ],
  "applescript": [
    "Shell",
    "#9aa0aa",
    "#5f6570"
  ],
  "scpt": [
    "Shell",
    "#9aa0aa",
    "#5f6570"
  ],
  "ahk": [
    "Shell",
    "#9aa0aa",
    "#5f6570"
  ],
  "ahk2": [
    "Shell",
    "#9aa0aa",
    "#5f6570"
  ],
  "ah2": [
    "Shell",
    "#9aa0aa",
    "#5f6570"
  ],
  "winc-project": [
    "Project",
    "#6fa3ff",
    "#1769fc"
  ],
  "code-workspace": [
    "Project",
    "#6fa3ff",
    "#1769fc"
  ],
  "sublime-project": [
    "Project",
    "#6fa3ff",
    "#1769fc"
  ],
  "ipr": [
    "Project",
    "#6fa3ff",
    "#1769fc"
  ],
  "json": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "jsonc": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "json5": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "jsonl": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "ndjson": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "geojson": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "topojson": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "jsonld": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "har": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "webmanifest": [
    "Json",
    "#e0bd6a",
    "#93700f"
  ],
  "yaml": [
    "Config",
    "#e57373",
    "#b23a3a"
  ],
  "yml": [
    "Config",
    "#e57373",
    "#b23a3a"
  ],
  "toml": [
    "Config",
    "#d89a6a",
    "#9a5a25"
  ],
  "ini": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "tscn": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "tres": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "godot": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "cfg": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "conf": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "config": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "properties": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "editorconfig": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "npmrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "yarnrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "nvmrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "prettierrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "eslintrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "babelrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "browserslistrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "stylelintrc": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "reg": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "desktop": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "service": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "xcconfig": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "cnf": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "htaccess": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "entitlements": [
    "Config",
    "#9aa0aa",
    "#5f6570"
  ],
  "env": [
    "Key",
    "#e0bd6a",
    "#93700f"
  ],
  "keep": [
    "Data",
    "#80858f",
    "#8a8f99"
  ],
  "csv": [
    "Table",
    "#7cc38a",
    "#2e8540"
  ],
  "tsv": [
    "Table",
    "#7cc38a",
    "#2e8540"
  ],
  "psv": [
    "Table",
    "#7cc38a",
    "#2e8540"
  ],
  "xls": [
    "Table",
    "#7cc38a",
    "#2e8540"
  ],
  "xlsx": [
    "Table",
    "#7cc38a",
    "#2e8540"
  ],
  "numbers": [
    "Table",
    "#7cc38a",
    "#2e8540"
  ],
  "ods": [
    "Table",
    "#7cc38a",
    "#2e8540"
  ],
  "sqlite": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "sqlite3": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "db": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "mdb": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "duckdb": [
    "Database",
    "#e0bd6a",
    "#93700f"
  ],
  "parquet": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "arrow": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "feather": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "avro": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "orc": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "h5": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "hdf5": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "npy": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "npz": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "pkl": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "pickle": [
    "Binary",
    "#e0bd6a",
    "#93700f"
  ],
  "md": [
    "Markdown",
    "#8fb3d9",
    "#44709e"
  ],
  "markdown": [
    "Markdown",
    "#8fb3d9",
    "#44709e"
  ],
  "mdx": [
    "Markdown",
    "#8fb3d9",
    "#44709e"
  ],
  "qmd": [
    "Markdown",
    "#8fb3d9",
    "#44709e"
  ],
  "tex": [
    "Letters",
    "#7cc38a",
    "#2e8540",
    "TEX"
  ],
  "ltx": [
    "Letters",
    "#7cc38a",
    "#2e8540",
    "TEX"
  ],
  "sty": [
    "Letters",
    "#7cc38a",
    "#2e8540",
    "TEX"
  ],
  "cls": [
    "Letters",
    "#7cc38a",
    "#2e8540",
    "TEX"
  ],
  "dtx": [
    "Letters",
    "#7cc38a",
    "#2e8540",
    "TEX"
  ],
  "rst": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "adoc": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "asciidoc": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "org": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "bib": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "typ": [
    "Text",
    "#8fb3d9",
    "#44709e"
  ],
  "txt": [
    "Text",
    "#9aa0aa",
    "#5f6570"
  ],
  "text": [
    "Text",
    "#9aa0aa",
    "#5f6570"
  ],
  "log": [
    "Text",
    "#9aa0aa",
    "#5f6570"
  ],
  "out": [
    "Text",
    "#9aa0aa",
    "#5f6570"
  ],
  "rtf": [
    "Text",
    "#9aa0aa",
    "#5f6570"
  ],
  "nfo": [
    "Text",
    "#9aa0aa",
    "#5f6570"
  ],
  "pdf": [
    "Text",
    "#e57373",
    "#b23a3a"
  ],
  "doc": [
    "Text",
    "#72a8e0",
    "#2f68a8"
  ],
  "docx": [
    "Text",
    "#72a8e0",
    "#2f68a8"
  ],
  "pages": [
    "Text",
    "#72a8e0",
    "#2f68a8"
  ],
  "odt": [
    "Text",
    "#72a8e0",
    "#2f68a8"
  ],
  "epub": [
    "Text",
    "#72a8e0",
    "#2f68a8"
  ],
  "ppt": [
    "Text",
    "#e68c66",
    "#b04f24"
  ],
  "pptx": [
    "Text",
    "#e68c66",
    "#b04f24"
  ],
  "odp": [
    "Text",
    "#e68c66",
    "#b04f24"
  ],
  "diff": [
    "Text",
    "#7cc38a",
    "#2e8540"
  ],
  "patch": [
    "Text",
    "#7cc38a",
    "#2e8540"
  ],
  "png": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "apng": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "jpg": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "jpeg": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "jpe": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "jfif": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "gif": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "webp": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "bmp": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "dib": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "ico": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "cur": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "icns": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "heic": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "heif": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "avif": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "tif": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "tiff": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "psd": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "raw": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "cr2": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "nef": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "dng": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "tga": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "exr": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "hdr": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "jxl": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "qoi": [
    "Image",
    "#b38be6",
    "#7246b5"
  ],
  "mp3": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "wav": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "flac": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "aac": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "m4a": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "ogg": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "oga": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "opus": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "aiff": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "aif": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "mid": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "midi": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "wma": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "caf": [
    "Audio",
    "#e38ac0",
    "#a83e7f"
  ],
  "mp4": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "m4v": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "mov": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "mkv": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "webm": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "avi": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "wmv": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "flv": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "mpg": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "mpeg": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "3gp": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "ogv": [
    "Video",
    "#e57373",
    "#b23a3a"
  ],
  "ttf": [
    "Font",
    "#e57373",
    "#b23a3a"
  ],
  "otf": [
    "Font",
    "#e57373",
    "#b23a3a"
  ],
  "woff": [
    "Font",
    "#e57373",
    "#b23a3a"
  ],
  "woff2": [
    "Font",
    "#e57373",
    "#b23a3a"
  ],
  "ttc": [
    "Font",
    "#e57373",
    "#b23a3a"
  ],
  "eot": [
    "Font",
    "#e57373",
    "#b23a3a"
  ],
  "pfb": [
    "Font",
    "#e57373",
    "#b23a3a"
  ],
  "zip": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "tar": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "gz": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "tgz": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "bz2": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "tbz2": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "xz": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "txz": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "zst": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "lz4": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "7z": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "rar": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "br": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "lz": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "lzma": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "zstd": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "tzst": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "tbz": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "z": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "lzh": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "lha": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "cab": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "jar": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "war": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "ear": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "whl": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "egg": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "crate": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "gem": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "nupkg": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "vsix": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "apk": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "aab": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "ipa": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "xpi": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "deb": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "rpm": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "pkg": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "dmg": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "iso": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "img": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "msi": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "snap": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "appimage": [
    "Archive",
    "#c9a06a",
    "#8a6420"
  ],
  "exe": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "dll": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "so": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "dylib": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "a": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "lib": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "o": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "obj": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "bin": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "class": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "pyc": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "pyo": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "pyd": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "wasm": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "elf": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "pdb": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "node": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "rlib": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "rmeta": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "dat": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "beam": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "elc": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "ko": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "jmod": [
    "Binary",
    "#9aa0aa",
    "#5f6570"
  ],
  "lock": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "lockb": [
    "Lock",
    "#80858f",
    "#8a8f99"
  ],
  "pem": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "crt": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "cer": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "der": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "p12": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "pfx": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "pub": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "asc": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "gpg": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "sig": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "keystore": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "jks": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "csr": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "key": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "p7b": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "p7c": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "crl": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "kdbx": [
    "Lock",
    "#e0bd6a",
    "#93700f"
  ],
  "ftl": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "po": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "pot": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "mo": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "strings": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "stringsdict": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "xcstrings": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "arb": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "resx": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "xlf": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ],
  "xliff": [
    "Data",
    "#5cc6b8",
    "#16806f"
  ]
};

const PLAIN: KindEntry = ["Plain", "#9aa0aa", "#6b707a"];
const DOCKER: KindEntry = ["Docker", "#5aa9e6", "#1d63b8"];
const KEY: KindEntry = ["Key", "#e0bd6a", "#93700f"];
const DATA_DIM: KindEntry = ["Data", "#80858f", "#8a8f99"];
const LICENSE: KindEntry = ["License", "#e0bd6a", "#93700f"];
const INFO: KindEntry = ["Info", "#8fb3d9", "#44709e"];
const TEXT_DOC: KindEntry = ["Text", "#8fb3d9", "#44709e"];

export function fileKind(name: string): KindEntry {
  const lower = name.toLowerCase();
  const dot = lower.indexOf(".");
  const stem = dot >= 0 ? lower.slice(0, dot) : lower;

  if (WHOLE[lower]) return WHOLE[lower];
  if (lower.startsWith("dockerfile.") || lower.endsWith(".dockerfile")) return DOCKER;
  if ((stem === "docker-compose" || stem === "compose") && (lower.endsWith(".yml") || lower.endsWith(".yaml"))) return DOCKER;
  if (lower.startsWith(".env.")) return KEY;
  if (stem.startsWith("requirements") && (lower.endsWith(".txt") || lower.endsWith(".in"))) {
    return ["Package", "#6ca6e0", "#2f6fb0"];
  }

  let ext = lower;
  if (lower.startsWith(".") && lower.indexOf(".", 1) < 0) {
    ext = lower.slice(1);
  } else {
    const last = lower.lastIndexOf(".");
    if (last >= 0) ext = lower.slice(last + 1);
  }

  let known = EXT[ext];
  if (!known && ext.endsWith("ignore")) known = DATA_DIM;

  const documentish = !known || known[0] === "Text" || known[0] === "Markdown";
  if (documentish) {
    if (stem.startsWith("license") || stem.startsWith("licence") || stem === "copying") return LICENSE;
    if (stem === "notice") return TEXT_DOC;
    if (stem.startsWith("readme")) return INFO;
  }
  return known ?? PLAIN;
}
