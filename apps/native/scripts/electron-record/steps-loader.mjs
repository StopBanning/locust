import { registerHooks } from 'node:module'
import { existsSync } from 'node:fs'
import { pathToFileURL, fileURLToPath } from 'node:url'
const root = process.env.LOCUST_REFEREE_ROOT
registerHooks({resolve(specifier,ctx,next){
 if (specifier === '@teammate/runtime-adapters/provider-error') return next(pathToFileURL(root+'/packages/runtime-adapters/src/provider-error.ts').href,ctx);
 if (specifier === '@teammate/runtime-adapters') return next(pathToFileURL(root+'/packages/runtime-adapters/src/index.ts').href,ctx);
 if (specifier.startsWith('.') && specifier.endsWith('.js') && ctx.parentURL?.startsWith('file:')){
  const src = new URL(specifier.slice(0,-3)+'.ts',ctx.parentURL)
  if (existsSync(fileURLToPath(src))) return next(src.href,ctx)
 }
 return next(specifier,ctx)
}})
