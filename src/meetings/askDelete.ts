import { createContext, useContext } from 'react'

export type Target = { id: number; title: string }

export const AskDelete = createContext<(target: Target) => void>(() => {})

/** Asks to delete a meeting, or to discard it when it is the one being recorded. */
export const useAskDelete = () => useContext(AskDelete)
