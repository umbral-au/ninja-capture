/**
 * Write the notices for everything the app includes, from the locked
 * dependencies. With `--check`, only fail if the committed file is out of date.
 */
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { project } from "./build-paths.mjs";

export const FILE = join(project, "THIRD-PARTY-NOTICES.txt");
const TARGETS = {
  "aarch64-apple-darwin": "macOS (Apple silicon)",
  "x86_64-apple-darwin": "macOS (Intel)",
  "x86_64-pc-windows-msvc": "Windows",
  "x86_64-unknown-linux-gnu": "Linux",
};
// The installers below are the ones this version of the Tauri CLI uses.
const TAURI_CLI = "2.11.4";
const INSTALLERS = [
  { name: "NSIS 3.11, in the .exe installer", licence: "zlib/libpng, and CPL-1.0 for its LZMA code", files: ["nsis.txt"] },
  { name: "nsis_tauri_utils 0.5.3, in the .exe installer", licence: "MIT", files: ["nsis-tauri-utils.txt"] },
  { name: "WiX Toolset 3.14.1, in the .msi installer", licence: "MS-RL", files: ["wix.txt"] },
];

// Words from the body of each licence, so a sentence that only names one does
// not count. A licence missing here has to be read before the app may use it.
const BODIES = {
  "0BSD": /Permission to use, copy, modify, and\/or distribute/i,
  "Apache-2.0": /TERMS AND CONDITIONS FOR USE, REPRODUCTION,? AND DISTRIBUTION/i,
  "BSD-2-Clause": /Redistribution and use in source and binary forms/i,
  "BSD-3-Clause": /Redistribution and use in source and binary forms.*(Neither the name|endorse or promote)/i,
  "BSL-1.0": /Boost Software License - Version 1\.0/i,
  "CC0-1.0": /CC0 1\.0 Universal/i,
  ISC: /Permission to use, copy, modify, and\/?(or)? distribute/i,
  MIT: /Permission is hereby granted, free of charge/i,
  "MIT-0": /Permission is hereby granted, free of charge/i,
  "MPL-2.0": /Mozilla Public License Version 2\.0.*1\.1\. .Contributor./i,
  "Unicode-3.0": /UNICODE LICENSE V3/i,
  Unlicense: /This is free and unencumbered software/i,
  Zlib: /provided .as-is., without any express/i,
};

const INTRODUCTION = `Axio Capture is Copyright 2026 Umbral, under the Apache License, Version 2.0. See
LICENSE and NOTICE. It includes work by other people, listed here with their
licences and copyright notices. Each part gives the numbers of its licence texts,
which are at the end. Where a part offers a choice of licences, every licence file
it came with is here. Where it came without one, the text is from its source
repository, or is the standard text of its licence with the authors it names.`;
const SOURCE = `The Windows installers also contain code from WiX and NSIS, listed below. Source:
https://github.com/wixtoolset/wix3/tree/wix3141rtm
https://sourceforge.net/projects/nsis/files/NSIS%203/3.11/`;

const squash = (text) => text.split(/\s+/).join(" ").trim();
const tidy = (text) => text.replace(/^\ufeff/, "").replace(/\r\n?|\f/g, "\n").replace(/[^\S\n]+$/gm, "").replace(/^\n+|\n+$/g, "");
const plain = (html) => html.replace(/&(?:#(\d+)|(\w+));/g, (all, code, name) =>
  code ? String.fromCodePoint(code) : { amp: "&", lt: "<", gt: ">", quot: '"' }[name] ?? all);
const words = (html) => squash(plain(html.replace(/<[^>]+>/g, "")));

/** Whether `texts` hold what the licence expression asks for. */
export function covered(licence, texts) {
  const all = texts.map(squash).join(" ");
  const rest = licence.replaceAll("/", " OR ").match(/[()]|[\w.+-]+/g);
  const list = (word, item, join) => () => {
    let result = item();
    while (rest[0] === word) {
      rest.shift();
      result = join(item(), result);
    }
    return result;
  };
  const one = () => {
    const word = rest.shift();
    if (word === "(") {
      const result = any();
      rest.shift();
      return result;
    }
    // An exception only adds permissions.
    if (rest[0] === "WITH") rest.splice(0, 2);
    return BODIES[word]?.test(all) ?? false;
  };
  const every = list("AND", one, (a, b) => a && b);
  const any = list("OR", every, (a, b) => a || b);
  return any();
}

/** What is wrong with the parts, one line each. */
export function problems(parts) {
  return parts.filter(({ licence, texts }) => !licence || !covered(licence, texts)).map(({ name, licence }) =>
    `${name} (${licence ?? "no licence named"}): there is no text for that licence. If upstream has one, add it to scripts/notices.`);
}

/** The whole file. Each section is a title, an introduction and its parts. */
export function render(sections) {
  const texts = new Map();
  const number = (text) => {
    const key = squash(text);
    if (!texts.has(key)) texts.set(key, tidy(text));
    return [...texts.keys()].indexOf(key) + 1;
  };
  const bar = "=".repeat(78);
  const body = sections.flatMap(([title, introduction, parts]) => [
    bar, title, bar, "", ...(introduction ? [introduction, ""] : []),
    ...parts.flatMap(({ name, licence, texts, where, lines = [] }) => {
      const numbers = [...new Set(texts.map(number))].sort((a, b) => a - b);
      const facts = [`Licence: ${licence}`, where && `In: ${where}`,
        numbers.length > 0 && `${numbers.length > 1 ? "Texts" : "Text"} ${numbers.join(", ")}`];
      return [name, `  ${facts.filter(Boolean).join("   ")}`, ...lines.map((line) => `  ${line}`)];
    }), "",
  ]);
  const printed = [...texts.values()].flatMap((text, index) =>
    ["-".repeat(78), `Text ${index + 1}`, "-".repeat(78), "", text, ""]);
  return [...body, bar, "Licence texts, by number", bar, "", ...printed].join("\n");
}

const read = (path) => tidy(readFileSync(path, "utf8"));
const own = (name) => read(join(project, "scripts/notices", name));

function licenceFiles(folder) {
  return readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && /^(licen[cs]e|copying|copyright|notice|unlicense|authors|.*[-_.]licen[cs]e)/i.test(entry.name))
    .map((entry) => join(entry.parentPath, entry.name))
    .filter((path) => {
      const inside = path.slice(folder.length + 1).replaceAll("\\", "/");
      // libdbus-sys carries D-Bus itself, which the app does not build in.
      return !/(^|\/)(tests?|benches|examples|vendor\/dbus)\/|\.(rs|toml|json|html|py|sh|[ch]|spdx)$/i.test(inside);
    })
    .sort();
}

function crates() {
  const cargo = (...args) => execFileSync("cargo", [...args, "--locked"], {
    cwd: join(project, "src-tauri"), encoding: "utf8", maxBuffer: 2 ** 28, stdio: ["ignore", "pipe", "inherit"],
  });
  const packages = new Map(JSON.parse(cargo("metadata", "--format-version", "1")).packages.map((it) => [`${it.name} ${it.version}`, it]));
  const where = new Map();
  for (const target of Object.keys(TARGETS)) {
    const tree = cargo("tree", "--target", target, "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}");
    for (const line of new Set(tree.trim().split("\n"))) {
      const [name, version] = line.split(" ");
      if (name === "axio-capture") continue;
      const crate = `${name} ${version.slice(1)}`;
      where.set(crate, new Set([...where.get(crate) ?? [], TARGETS[target]]));
    }
  }
  const extra = JSON.parse(own("crates.json"));
  return [...where].sort(([a], [b]) => a < b ? -1 : 1).map(([name, systems]) => {
    const { name: plain, license, manifest_path, authors } = packages.get(name);
    const added = Object.entries(extra).find(([key]) => key.endsWith("*") ? plain.startsWith(key.slice(0, -1)) : plain === key)?.[1];
    const shipped = licenceFiles(dirname(manifest_path)).map(read);
    return {
      name,
      licence: license,
      where: systems.size === Object.keys(TARGETS).length ? "all" : [...systems].join(", "),
      texts: added ? [...shipped, ...added.map(own)] : shipped,
      lines: added && authors.length > 0 ? [`Authors: ${authors.map((author) => author.replace(/\s*<.*/, "")).join(", ")}`] : [],
    };
  });
}

function pages() {
  const modules = join(project, "node_modules");
  const from = (name) => {
    const { version, license, dependencies = {} } = JSON.parse(read(join(modules, name, "package.json")));
    // Vite lists what its own tools are made of after its licence.
    const texts = licenceFiles(join(modules, name)).map((path) => read(path).split("\n# Licenses of bundled dependencies")[0]);
    return { part: { name: `${name} ${version}`, licence: license, texts }, dependencies: Object.keys(dependencies) };
  };
  const all = (name) => {
    const { part, dependencies } = from(name);
    return [part, ...dependencies.flatMap(all)];
  };
  const { dependencies } = JSON.parse(read(join(project, "package.json")));
  const tslib = read(join(modules, "@tauri-apps/api/external/tslib/tslib.es6.js")).match(/\/\*+\n([\s\S]*?)\*+ \*\//)?.[1];
  return [
    ...Object.keys(dependencies).flatMap(all),
    { name: "tslib, inside @tauri-apps/api", licence: "0BSD", texts: tslib ? [tslib] : [] },
    { ...from("vite").part, name: "Vite, its page loader" },
  ];
}

/** Rust's own library, from the notice file that comes with the compiler. */
function library() {
  const root = execFileSync("rustc", ["--print", "sysroot"], { cwd: project, encoding: "utf8" }).trim();
  const folder = join(root, "share/doc/rust");
  const [inside, outside] = readFileSync(join(folder, "COPYRIGHT-library.html"), "utf8").split('<h2 id="out-of-tree-dependencies">');
  const shared = [["MPL-2.0", own("mpl-2.0.txt")],
    ...readdirSync(join(folder, "licenses")).sort().map((file) => [basename(file, ".txt"), read(join(folder, "licenses", file))])];
  const files = [];
  for (const [, key, value] of inside.matchAll(/<b>(File\/Directory|License|Copyright):<\/b>(.*?)<\/p>/gs)) {
    if (key === "File/Directory") files.push({ name: words(value).replace(/^\.$/, "Everything but the parts below"), lines: [] });
    else if (key === "License") files.at(-1).licence = words(value);
    else files.at(-1).lines.push(`Copyright: ${words(value)}`);
  }
  const field = (html, name) => words(html.match(new RegExp(`<b>${name}:</b>(.*?)</p>`, "s"))?.[1] ?? "");
  const parts = outside.split("<h3>📦 ").slice(1).map((html) => {
    const authors = field(html, "Authors");
    return {
      name: words(html.split("</h3>")[0]).replace(/-(?=\d+\.\d+\.\d)/, " "),
      licence: field(html, "License"),
      texts: [...html.matchAll(/<pre>(.*?)<\/pre>/gs)].map(([, text]) => plain(text)),
      lines: authors ? [`Authors: ${authors}`] : [],
    };
  });
  // Rust keeps these licences once, and a part without its own text means them.
  return [...files, ...parts].map(({ texts = [], ...part }) => ({
    ...part,
    texts: covered(part.licence, texts) ? texts
      : [...texts, ...shared.filter(([name]) => part.licence.split(/[^\w.-]+/).includes(name)).map(([, text]) => text)],
  }));
}

/** The file, with sections that only one package needs before the texts. */
export function build(more = []) {
  const rust = crates();
  const web = pages();
  const std = library();
  const { version } = JSON.parse(read(join(project, "node_modules/@tauri-apps/cli/package.json")));
  const wrong = problems([...rust, ...web, ...std]);
  if (version !== TAURI_CLI) wrong.push(`The Tauri CLI is ${version}, not ${TAURI_CLI}. Check which NSIS and WiX it uses, then update scripts/notices.mjs.`);
  const file = render([
    ["Axio Capture: notices for the software it includes", INTRODUCTION, []],
    ["Parts whose licence asks for their source", SOURCE, rust.filter(({ licence }) => /MPL/.test(licence))
      .map(({ name, ...part }) => ({ ...part, name, lines: [`Included unchanged. Source: https://crates.io/crates/${name.replace(" ", "/")}`] }))],
    ["Rust crates", "Everything compiled into the app from https://crates.io. The address of each is\nhttps://crates.io/crates/NAME/VERSION", rust],
    ["Code in the app's own pages", "", web],
    ["The Rust standard library", "From the notice file that comes with Rust. It includes parts for systems Axio\nCapture does not run on.", std],
    ["Windows installers", "", INSTALLERS.map(({ files, ...part }) => ({ ...part, texts: files.map(own) }))],
    ...more,
  ]);
  return { wrong, file };
}

if (process.argv[1] === import.meta.filename) {
  const { wrong, file } = build();
  if (wrong.length === 0 && !process.argv.includes("--check")) writeFileSync(FILE, file);
  else if (wrong.length === 0 && (!existsSync(FILE) || readFileSync(FILE, "utf8") !== file)) {
    wrong.push("THIRD-PARTY-NOTICES.txt is out of date. Run `pnpm notices` and commit the result.");
  }
  for (const line of wrong) console.error(line);
  if (wrong.length > 0) process.exitCode = 1;
  else console.log("The notices cover every dependency.");
}
