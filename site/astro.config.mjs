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
      components: { SiteTitle: './src/SiteTitle.astro' },
      customCss: ['./src/style.css'],
      social: [
        { icon: 'github', label: 'GitHub', href: 'https://github.com/razzeee/gilt' },
      ],
      sidebar: [
        { label: 'Start here', items: ['start', 'guides/project'] },
        { label: 'Guides', items: ['agent-review', 'contracts'] },
        { label: 'Reference', items: ['commands'] },
        { label: 'Benchmarks', link: 'https://razzeee.github.io/language-benchmarks/' },
      ],
    }),
  ],
});
