import { bindings, defineConfig } from "cf/config";

export default defineConfig({
	worker: {
		name: "lumenfin-sync",
		compatibilityDate: "2025-12-01",
		entrypoint: "src/index.ts",
		env: {
			DB: bindings.d1({
				name: "lumenfin-sync",
				id: "ed5fe164-f3b5-4a5a-a804-5191424238bd",
			}),
		},
	},
});
