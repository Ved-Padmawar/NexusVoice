/** A read of a mirrored list at a revision is current for good. A failed one is
 *  retried, soon, so the change it was for still shows. */
export const AT_REVISION = { staleTime: Infinity, retry: 2, retryDelay: (failures: number) => 100 * 2 ** failures } as const
