import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';

export default defineConfig({
  site: 'https://razzeee.github.io',
  base: '/gilt',
  publicDir: '../assets',
  integrations: [
    starlight({
      title: 'gilt',
      favicon: '/icon.svg',
      logo: { src: '../assets/icon.svg' },
      customCss: ['./src/style.css'],
      social: [
        { icon: 'github', label: 'GitHub', href: 'https://github.com/razzeee/gilt' },
      ],
      sidebar: [
        { label: 'Start here', items: [{ label: 'Catch a broken change', link: '/' }] },
        { label: 'Guides', items: ['contracts', 'agent-review'] },
        { label: 'Reference', items: ['commands'] },
      ],
    }),
  ],
});
