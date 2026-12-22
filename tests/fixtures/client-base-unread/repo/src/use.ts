import api from './api';

export const useSpread = () => api.spread();
export const useSpreadImported = () => api.spreadImported();
export const useSpreadOnly = () => api.spreadOnly();
export const useImported = () => api.imported();
export const usePlain = () => api.plain();
export const useImportedValue = () => api.importedValue();
export const useFallback = () => api.fallback();
export const useConditional = () => api.conditional();
export const useNone = () => api.none();
export const useNoKey = () => api.noKey();
export const useRelative = () => api.relative();
export const useLiteral = () => api.literal();
// Two requests on one line: each keeps its own base.
export const useBoth = () => [api.spread(), api.none()];
export const useNoKeyImported = () => api.noKeyImported();
export const useNoKeyOptions = () => api.noKeyOptions();
