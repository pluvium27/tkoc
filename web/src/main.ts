import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { tokenizers } from "./state/tokenizers.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("找不到 #app");

// Catalog and cached local tokenizers; both are independent of the UI tree.
void tokenizers.init();

const app = mount(App, { target });

export default app;
