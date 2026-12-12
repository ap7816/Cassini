import { describe, expect, it } from 'vitest';
import type { Game } from '../../types';
import { rangerJeu } from './ajouterJeuLocal';
import { createGameFromPath } from './createGameFromPath';

const CHEMIN = 'C:\\Jeux\\Celeste\\Celeste.exe';

function jeu(partiel: Partial<Game> & { id: string }): Game {
  return {
    title: partiel.id,
    platform: 'Other',
    installed: true,
    lastPlayedAt: null,
    ...partiel,
  };
}

describe('createGameFromPath', () => {
  it('tire le titre du nom de fichier quand on ne lui en donne pas', () => {
    expect(createGameFromPath(CHEMIN).title).toBe('Celeste');
  });

  it('préfère le titre fourni', () => {
    expect(createGameFromPath(CHEMIN, 'Celeste Farewell').title).toBe('Celeste Farewell');
  });

  it("retombe sur le nom de fichier quand le titre n'est que des espaces", () => {
    expect(createGameFromPath(CHEMIN, '   ').title).toBe('Celeste');
  });

  it('donne le même identifiant au même chemin, et un autre à un autre', () => {
    // L'identifiant vient du chemin : c'est ce qui fait qu'un même exécutable
    // ajouté deux fois ne crée pas deux jeux.
    expect(createGameFromPath(CHEMIN).id).toBe(createGameFromPath(CHEMIN, 'Autre nom').id);
    expect(createGameFromPath(CHEMIN).id).not.toBe(
      createGameFromPath('C:\\Jeux\\Hades\\Hades.exe').id,
    );
  });
});

describe('rangerJeu', () => {
  it('met le nouveau venu en tête', () => {
    const avant = [jeu({ id: 'steam-620' })];
    const neuf = createGameFromPath(CHEMIN);
    expect(rangerJeu(avant, neuf).map((g) => g.id)).toEqual([
      'local-' + neuf.id.slice(6),
      'steam-620',
    ]);
  });

  it("n'ajoute pas deux fois le même exécutable", () => {
    const neuf = createGameFromPath(CHEMIN);
    const apres = rangerJeu(rangerJeu([], neuf), neuf);
    expect(apres).toHaveLength(1);
  });

  it('corrige le titre et le chemin, et garde ce qui appartient à l’utilisateur', () => {
    // Réajouter un exécutable est la façon de le renommer. Ce qui a été posé à
    // la main dessus depuis — favori, tags, image — n'a aucune raison de
    // disparaître pour autant.
    const neuf = createGameFromPath(CHEMIN);
    const enrichi: Game = {
      ...neuf,
      title: 'ancien titre',
      favorite: true,
      tags: ['enCours'],
      customImageUrl: 'data:image/png;base64,xxx',
    };

    const renomme = createGameFromPath(CHEMIN, 'Celeste');
    const [resultat] = rangerJeu([enrichi], renomme);

    expect(resultat.title).toBe('Celeste');
    expect(resultat.launchUrl).toBe(CHEMIN);
    expect(resultat.favorite).toBe(true);
    expect(resultat.tags).toEqual(['enCours']);
    expect(resultat.customImageUrl).toBe('data:image/png;base64,xxx');
  });

  it('range le jeu sous la plateforme « Autre », qui lui donne son système', () => {
    // Aucun scanner ne possède cette plateforme, donc un scan ne marquera
    // jamais ce jeu désinstallé, et la galaxie lui fait un système de
    // lui-même dès qu'il contient quelque chose.
    expect(createGameFromPath(CHEMIN).platform).toBe('Other');
  });
});
