import type { Game } from '../../types';
import { createGameFromPath } from './createGameFromPath';
import { pickGameFile } from './pickGameFile';
import { loadGamesFromStorage, saveGamesToStorage } from './libraryStorage';

/**
 * Ajouter à la bibliothèque un programme qu'aucun launcher ne connaît.
 *
 * C'est la réponse à la question que pose le reste du projet : tant que
 * Cassini ne montre que ce que Steam et Epic savent déjà, il ajoute une étape
 * entre l'utilisateur et son jeu. Dès qu'il range ce qu'aucun launcher ne
 * connaît — un jeu acheté hors boutique, un émulateur, Godot, Blender —, il
 * devient le seul endroit où tout est.
 *
 * Le travail passe par le stockage et non par un état de React, parce que deux
 * pages affichent la même bibliothèque et qu'elles s'abonnent toutes les deux
 * aux changements (`subscribeGames`). Écrire là met les deux à jour, d'où que
 * vienne l'ajout.
 */

export type ResultatAjout =
  | { ok: true; jeu: Game }
  /** L'utilisateur a renoncé, au choix du fichier ou à la saisie du titre. */
  | { ok: false; annule: true }
  | { ok: false; annule: false; message: string };

/**
 * Demande un fichier, puis un titre, puis range le jeu.
 *
 * Le titre est demandé à l'appelant plutôt que décidé ici : la saisie est
 * affaire d'interface, et le service n'a pas à connaître le dialogue employé.
 * Il arrive pré-rempli avec le nom du fichier sans son extension, qui est juste
 * assez souvent pour qu'on n'ait qu'à valider.
 */
export async function ajouterJeuLocal(
  demanderTitre: (defaut: string) => Promise<string | null>,
): Promise<ResultatAjout> {
  const choisi = await pickGameFile();
  if (!choisi.ok) {
    if (choisi.reason === 'CANCELLED') return { ok: false, annule: true };
    return { ok: false, annule: false, message: choisi.message };
  }

  const propose = createGameFromPath(choisi.path);
  const titre = await demanderTitre(propose.title);
  if (titre === null) return { ok: false, annule: true };

  const jeu = createGameFromPath(choisi.path, titre);
  saveGamesToStorage(rangerJeu(loadGamesFromStorage(), jeu));
  return { ok: true, jeu };
}

/**
 * Place le jeu dans la bibliothèque, ou met à jour celui qui porte son
 * identifiant.
 *
 * L'identifiant vient du chemin : réajouter le même exécutable n'en fait pas un
 * second, cela corrige celui qui est là. Et le nouveau passe en tête, parce que
 * c'est celui qu'on vient d'ajouter qu'on veut voir.
 *
 * Ce qui appartient à l'utilisateur est conservé quand le jeu existait déjà :
 * son favori, ses tags, l'image qu'il a choisie. Seuls le titre et le chemin
 * sont repris, qui sont précisément ce qu'on vient de dire.
 */
export function rangerJeu(precedents: Game[], jeu: Game): Game[] {
  const existant = precedents.find((g) => g.id === jeu.id);
  if (!existant) return [jeu, ...precedents];
  return precedents.map((g) =>
    g.id === jeu.id ? { ...existant, title: jeu.title, launchUrl: jeu.launchUrl } : g,
  );
}
