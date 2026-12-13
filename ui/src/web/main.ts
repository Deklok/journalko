import '../tokens.css';
import './web.css';
import { mount } from 'svelte';
import { phone } from '../lib/phone.svelte';
import Web from './Web.svelte';

const narrow = window.matchMedia('(max-width: 639px)');
function layout() {
  phone.current = narrow.matches;
  document.documentElement.classList.toggle('phone', narrow.matches);
}
narrow.addEventListener('change', layout);
layout();

const app = mount(Web, { target: document.getElementById('app')! });

export default app;
