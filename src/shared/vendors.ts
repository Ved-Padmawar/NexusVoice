import type { ComponentType, SVGProps } from 'react'
import openai from '../assets/providers/openai.svg?react'
import anthropic from '../assets/providers/anthropic.svg?react'
import ollama from '../assets/providers/ollama.svg?react'
import lmstudio from '../assets/providers/lmstudio.svg?react'
import openrouter from '../assets/providers/openrouter.svg?react'
import nvidia from '../assets/providers/nvidia.svg?react'
import ibm from '../assets/providers/ibm.svg?react'
import qwen from '../assets/providers/qwen.svg?react'
import cohere from '../assets/providers/cohere.svg?react'
import moonshinePng from '../assets/providers/moonshine.png'

/** Every vendor logo, for the provider picker and the model catalog. Inlined
 *  at build time: the CSP blocks fetching them. */

type Vendor = {
  Mark: ComponentType<SVGProps<SVGSVGElement>>
  /** Brand colour, or `null` when the file carries its own (Claude, Qwen, Cohere).
   *  A black-or-white logo takes the text colour, to show on any theme. */
  color: string | null
}

export const VENDORS = {
  openai: { Mark: openai, color: 'light-dark(#0B7F62, #10A37F)' },
  anthropic: { Mark: anthropic, color: null },
  ollama: { Mark: ollama, color: 'var(--fg)' },
  lmstudio: { Mark: lmstudio, color: 'light-dark(#4B27E5, #8F78FF)' },
  openrouter: { Mark: openrouter, color: null },
  nvidia: { Mark: nvidia, color: 'light-dark(#4F7D00, #76B900)' },
  ibm: { Mark: ibm, color: 'light-dark(#0F62FE, #78A9FF)' },
  qwen: { Mark: qwen, color: null },
  cohere: { Mark: cohere, color: null },
} as const satisfies Record<string, Vendor>

export type VendorId = keyof typeof VENDORS

/** Moonshine publishes only a raster logo, so it renders as an image. */
export const RASTER = { moonshine: moonshinePng } as const

export type RasterId = keyof typeof RASTER

export const isRaster = (v: string): v is RasterId => v in RASTER

/** Which vendor trained each model family. */
const FAMILY_VENDOR: Record<string, VendorId | RasterId> = {
  whisper: 'openai',
  parakeet: 'nvidia',
  nemotron: 'nvidia',
  canary: 'nvidia',
  granite: 'ibm',
  qwen3asr: 'qwen',
  cohere: 'cohere',
  moonshine: 'moonshine',
}

export const VENDOR_NAME: Record<VendorId | RasterId, string> = {
  openai: 'OpenAI', anthropic: 'Anthropic', ollama: 'Ollama', lmstudio: 'LM Studio', openrouter: 'OpenRouter',
  nvidia: 'NVIDIA', ibm: 'IBM', qwen: 'Qwen', cohere: 'Cohere', moonshine: 'Moonshine',
}

export function vendorForFamily(family: string): VendorId | RasterId | null {
  return FAMILY_VENDOR[family.replace(/-/g, '')] ?? null
}
