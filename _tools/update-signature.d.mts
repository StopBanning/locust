export declare const UPDATE_SIGNING_KEY_FILE: string
export declare function updateManifest(version: string, name: string, sha256: string): string
export declare function signUpdate(keyPem: string, version: string, name: string, sha256: string): string
export declare function signatureFile(keyPem: string, version: string, name: string, sha256: string): string
export declare function publicHalf(keyPem: string): string
