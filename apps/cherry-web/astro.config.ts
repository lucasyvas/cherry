/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { defineConfig } from 'astro/config';
import node from '@astrojs/node';
import react from '@astrojs/react';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';

const upstream = process.env.CHERRY_WEB_API_URL ?? 'http://127.0.0.1:3000';

export default defineConfig({
  output: 'static',
  adapter: node({ mode: 'standalone' }),
  server: { host: true, port: 5173 },
  vite: {
    plugins: [tailwindcss()],
    optimizeDeps: {
      include: [
        '@base-ui/react/button',
        '@base-ui/react/input',
        '@base-ui/react/menu',
        'class-variance-authority',
        'cn',
      ],
    },
    server: {
      watch: {
        ignored: ['**/.astro/**'],
      },
      proxy: {
        '/v1': {
          target: upstream,
          changeOrigin: true,
        },
        '/api/docs': {
          target: upstream,
          changeOrigin: true,
        },
      },
    },
  },
  integrations: [
    starlight({
      title: 'Cherry',
      description:
        'Cherry is a server-driven UI compiler: turn an intent into a validated A2UI v1.0 surface built from your own data.',
      customCss: ['./src/styles/global.css'],
      components: {
        Header: './src/components/Header.astro',
      },
      editLink: {
        baseUrl: 'https://github.com/lucasyvas/cherry/edit/main/apps/cherry-web/',
      },
      social: [
        {
          icon: 'github',
          label: 'GitHub',
          href: 'https://github.com/lucasyvas/cherry',
        },
      ],
      head: [
        {
          tag: 'link',
          attrs: { rel: 'icon', href: '/favicon.svg', type: 'image/svg+xml' },
        },
      ],
      sidebar: [
        { label: 'Getting started', link: '/getting-started/' },
        { label: 'Playground', link: '/playground/' },
        { label: 'Account', link: '/account/' },
        {
          label: 'Concepts',
          items: [
            { label: 'Organizations & tenancy', link: '/concepts/organizations/' },
            { label: 'Databases', link: '/concepts/databases/' },
            { label: 'Catalogues & components', link: '/concepts/catalogues/' },
            { label: 'The A2UI surface', link: '/concepts/a2ui/' },
            { label: 'Apps', link: '/concepts/apps/' },
            { label: 'Models', link: '/concepts/models/' },
            { label: 'Views & rendering', link: '/concepts/views/' },
          ],
        },
        {
          label: 'Guides',
          items: [
            { label: 'Render your first view', link: '/guides/render-your-first-view/' },
            { label: 'Connect a database', link: '/guides/connect-a-database/' },
            { label: 'Author a catalogue', link: '/guides/author-a-catalogue/' },
            { label: 'Backwards compatibility', link: '/guides/backwards-compatibility/' },
            { label: 'Embed the SDK', link: '/guides/embed-the-sdk/' },
          ],
        },
        {
          label: 'HTTP API',
          items: [{ label: 'Overview', link: '/http-api/' }],
        },
        {
          label: 'Client SDK',
          items: [
            { label: 'JavaScript', link: '/sdk/javascript/' },
            { label: 'React', link: '/sdk/react/' },
          ],
        },
        {
          label: 'Operations',
          items: [
            { label: 'Configuration', link: '/operations/configuration/' },
            { label: 'Migrations', link: '/operations/migrations-and-seeding/' },
          ],
        },
        { label: 'Troubleshooting', link: '/troubleshooting/' },
      ],
    }),
    react(),
  ],
});
