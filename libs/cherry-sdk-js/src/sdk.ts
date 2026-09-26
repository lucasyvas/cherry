/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * The wasm-bindgen bridge: initialize the module once, then parse a raw tree
 * against a catalogue into the tagged render plan.
 */

import init, {
  canonicalCatalogue as wasmCanonicalCatalogue,
  parseNode as wasmParseNode,
} from 'cherry-sdk';

import type { PlanNode } from './types';

let ready: Promise<void> | undefined;

/** Initialize the WASM core, once. Safe to call repeatedly. */
export function initSdk(): Promise<void> {
  ready ??= init().then(() => undefined);
  return ready;
}

/** Validate a catalogue and return its canonical JSON form. */
export async function canonicalCatalogue(catalogue: string): Promise<string> {
  await initSdk();
  return wasmCanonicalCatalogue(catalogue);
}

/** Type-check a raw layout tree against a catalogue, returning the render plan. */
export async function parseNode(catalogue: string, tree: string): Promise<PlanNode> {
  await initSdk();
  return JSON.parse(wasmParseNode(catalogue, tree)) as PlanNode;
}
