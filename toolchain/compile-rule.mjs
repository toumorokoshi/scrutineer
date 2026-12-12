#!/usr/bin/env node
import { build } from "esbuild";
import { componentize } from "@bytecodealliance/componentize-js";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const DEFAULT_WORLD = "rule-world";
const DISABLED_WASI_FEATURES = ["stdio", "random", "clocks", "http", "fetch-event"];
const EXTERNAL_WIT_MODULES = ["scrutineer:core/*"];

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i];
    const value = argv[i + 1];
    if (!key?.startsWith("--") || value === undefined) {
      throw new Error(`Invalid argument pair: ${key} ${value}`);
    }
    args[key.slice(2)] = value;
  }
  if (!args.input || !args.wit || !args.output) {
    throw new Error(
      "Usage: compile-rule.mjs --input <rule.ts> --wit <wit-path> --output <rule.wasm> [--world <world-name>]",
    );
  }
  return {
    input: resolve(args.input),
    wit: resolve(args.wit),
    output: resolve(args.output),
    world: args.world ?? DEFAULT_WORLD,
  };
}

async function bundleTypeScript(inputPath, tempDir) {
  const result = await build({
    entryPoints: [inputPath],
    bundle: true,
    format: "esm",
    target: "es2022",
    platform: "neutral",
    mainFields: ["module", "main"],
    external: EXTERNAL_WIT_MODULES,
    write: false,
  });

  if (result.outputFiles.length !== 1) {
    throw new Error(`Expected 1 bundled output file, got ${result.outputFiles.length}`);
  }

  const bundledPath = join(tempDir, "rule.mjs");
  await writeFile(bundledPath, result.outputFiles[0].text, "utf8");
  return bundledPath;
}

async function main() {
  const { input, wit, output, world } = parseArgs(process.argv.slice(2));
  const tempDir = await mkdtemp(join(tmpdir(), "scrutineer-compile-"));

  try {
    const bundledPath = await bundleTypeScript(input, tempDir);
    const { component } = await componentize({
      sourcePath: bundledPath,
      witPath: wit,
      worldName: world,
      disableFeatures: DISABLED_WASI_FEATURES,
    });
    await writeFile(output, component);
  } finally {
    await rm(tempDir, { recursive: true, force: true });
  }
}

main().catch((err) => {
  process.stderr.write(`${err instanceof Error ? err.stack ?? err.message : String(err)}\n`);
  process.exit(1);
});
