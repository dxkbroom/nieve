import type { APIRoute } from 'astro';
import { getCollection } from 'astro:content';
import sharp from 'sharp';

export async function getStaticPaths() {
  return (await getCollection('docs')).map(({ id, data }) => ({
    params: { slug: id === 'index' ? 'home' : id },
    props: { title: data.title, description: data.description },
  }));
}

function label(text: string, font: string, color: string, top: number, height: number) {
  const escaped = text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
  return {
    input: {
      text: {
        text: `<span foreground="${color}">${escaped}</span>`,
        font,
        width: 1032,
        height,
        rgba: true,
      },
    },
    top,
    left: 84,
  };
}

export const GET: APIRoute = async ({ props }) => {
  const { title, description } = props;
  const image = await sharp({ create: { width: 1200, height: 630, channels: 3, background: '#141923' } })
    .composite([
      {
        input: { create: { width: 1200, height: 12, channels: 3, background: '#83bdf7' } },
        left: 0,
        top: 0,
      },
      label('Nieve  /  Reference', 'sans bold 30', '#a4d7ff', 80, 38),
      label(title, 'sans bold 76', '#ffffff', 207, 145),
      label(description ?? '', 'sans 36', '#c5cfde', 403, 148),
    ])
    .webp({ quality: 92 })
    .toBuffer();
  return new Response(new Uint8Array(image), { headers: { 'Content-Type': 'image/webp' } });
};
