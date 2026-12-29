/**
 * Transaction / Yjs update origin used for everything that arrives from the
 * server. Local listeners ignore updates carrying this origin so they are
 * never echoed back or treated as local edits.
 */
export const REMOTE_ORIGIN = Symbol("writer-remote");
