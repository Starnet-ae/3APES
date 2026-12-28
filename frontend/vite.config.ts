import {defineConfig} from 'vite';
import {nodePolyfills} from 'vite-plugin-node-polyfills';
export default defineConfig({plugins:[nodePolyfills({include:['buffer','crypto','stream','process','util','assert','events'],globals:{Buffer:true,global:true,process:true}})]});
