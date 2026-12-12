//! Les jeux Epic, dans deux générations de launcher.
//!
//! Epic a réécrit son launcher fin 2026, et le nouveau ne range plus rien au
//! même endroit. L'ancien tenait un fichier `.item` par jeu dans
//! `%PROGRAMDATA%\Epic\EpicGamesLauncher\Data\Manifests`, dossier qu'il
//! **supprime** en migrant. Le nouveau écrit une ligne par installation dans
//! `%LOCALAPPDATA%\com.epicgames.eglv2\installations.jsonl`, et range à côté
//! les titres et les tailles, chacun dans son cache.
//!
//! Les deux sont lus. La migration ne se fait pas le même jour chez tout le
//! monde, et ne lire que le nouveau ferait disparaître la bibliothèque de qui
//! n'a pas encore changé — ce qui est exactement ce qui vient d'arriver dans
//! l'autre sens.
//!
//! Ce qui ne change pas, et c'est heureux : le champ `artifactId` du nouveau
//! format est l'ancien `AppName`, vérifié sur deux jeux dont l'un porte un nom
//! lisible et l'autre un identifiant. L'identifiant Cassini d'un jeu et son
//! adresse de lancement restent donc les mêmes, et personne ne perd ses
//! favoris ni ses tags en migrant.

use crate::steam_scan::GameDto;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

/// Ce que Cassini trouve de l'ancien launcher.
#[derive(Debug, PartialEq)]
pub enum EtatV1 {
    /// Aucune trace. Rien à signaler : tout le monde n'a pas l'ancien.
    Absent,
    /// Il est là, son dossier de manifestes aussi.
    Pret(PathBuf),
    /// Il est là, mais son dossier de manifestes a disparu. Epic ne connaît
    /// alors plus aucun de ses jeux, et ne les affiche pas davantage que nous.
    /// Vu sur une machine après que le désinstalleur du launcher a emporté sa
    /// base : les jeux restaient sur le disque, avec leur `.egstore`, sans que
    /// rien ne les relie à Epic.
    SansManifestes(PathBuf),
}

/// Scanne les jeux Epic installés, quelle que soit la génération du launcher.
pub fn scan_epic_games() -> Result<Vec<GameDto>, String> {
    let mut jeux: Vec<GameDto> = Vec::new();
    let mut vus: HashSet<String> = HashSet::new();
    let mut trouve_un_launcher = false;

    // Le launcher réécrit d'abord : quand les deux sont là, c'est lui qui tient
    // la liste à jour, et ses entrées doivent gagner.
    if let Some(dossier) = dossier_v2() {
        trouve_un_launcher = true;
        for jeu in lire_installations_v2(&dossier)? {
            if vus.insert(jeu.id.clone()) {
                jeux.push(jeu);
            }
        }
    }

    match etat_v1() {
        EtatV1::Pret(manifestes) => {
            trouve_un_launcher = true;
            for jeu in lire_manifestes_v1(&manifestes)? {
                if vus.insert(jeu.id.clone()) {
                    jeux.push(jeu);
                }
            }
        }
        // Base perdue, et rien du côté du nouveau launcher pour compenser :
        // c'est le cas qu'il faut expliquer, parce qu'Epic lui-même n'affiche
        // plus rien et que l'utilisateur croira que Cassini a un défaut.
        EtatV1::SansManifestes(donnees) if !trouve_un_launcher => {
            return Err(format!(
                "Epic Games Launcher est installé, mais son dossier de manifestes est absent ({}). \
                 Epic a perdu la liste de ses jeux : il ne les affiche pas non plus. Pour la \
                 reconstruire, relancer l'installation de chaque jeu depuis Epic en visant le \
                 dossier où il se trouve déjà : Epic reconnaît les fichiers, vérifie au lieu de \
                 télécharger, et réécrit son manifeste.",
                donnees.join("Manifests").display()
            ))
        }
        _ => {}
    }

    if !trouve_un_launcher {
        return Err("Epic Games Launcher introuvable.".to_string());
    }

    jeux.sort_by_key(|g| g.title.to_lowercase());
    Ok(jeux)
}

// ── Launcher réécrit (2026) ──────────────────────────────────────────────

/// Le dossier de données du launcher réécrit, s'il est là.
///
/// C'est un dossier Tauri, nommé d'après l'identifiant de l'application, d'où
/// la forme inhabituelle. Il n'a pas de clé de registre qui le désigne : le
/// nouveau launcher n'écrit plus `AppDataPath`, que l'ancien posait sous
/// `HKLM\SOFTWARE\Epic Games\EpicGamesLauncher`.
fn dossier_v2() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let p = PathBuf::from(local).join("com.epicgames.eglv2");
    if p.join("installations.jsonl").is_file() {
        Some(p)
    } else {
        None
    }
}

/// Lit `installations.jsonl` : une ligne d'en-tête, puis une par installation.
fn lire_installations_v2(dossier: &Path) -> Result<Vec<GameDto>, String> {
    let fichier = dossier.join("installations.jsonl");
    let contenu = fs::read_to_string(&fichier)
        .map_err(|e| format!("Lecture impossible de {} : {e}", fichier.display()))?;

    let titres = catalogue_v2(dossier);
    let tailles = tailles_v2(dossier);

    let mut out = Vec::new();
    for ligne in contenu.lines() {
        if ligne.trim().is_empty() {
            continue;
        }
        // Une ligne illisible ne doit pas emporter les autres : le fichier est
        // réécrit en entier par le launcher, et on peut le lire pendant.
        let Ok(v) = serde_json::from_str::<Value>(ligne) else {
            continue;
        };
        if let Some(jeu) = entree_v2(&v, dossier, &titres, &tailles) {
            out.push(jeu);
        }
    }
    Ok(out)
}

/// Une installation du nouveau format, ou rien si la ligne n'en décrit pas une.
///
/// La ligne d'en-tête (`{"version":1,…}`) tombe d'elle-même : elle n'a ni
/// `artifactId` ni `dir`.
fn entree_v2(
    v: &Value,
    dossier: &Path,
    titres: &HashMap<String, String>,
    tailles: &HashMap<String, u64>,
) -> Option<GameDto> {
    let artifact_id = v.get("artifactId")?.as_str()?.to_string();
    let dir = v.get("dir")?.as_str()?;

    // Le dossier fait foi, comme pour l'ancien format : une entrée survit à la
    // désinstallation le temps que le launcher réécrive son fichier.
    //
    // `complete` n'est délibérément pas regardé. Il vaut `false` pour un jeu
    // parfaitement jouable dont une partie du contenu se télécharge à la
    // demande — Fortnite est dans ce cas —, et s'en servir le ferait
    // disparaître de la bibliothèque.
    if !Path::new(dir).is_dir() {
        return None;
    }

    let item_id = v.get("itemId").and_then(|x| x.as_str()).unwrap_or_default();
    let installation_id = v
        .get("installationId")
        .and_then(|x| x.as_str())
        .unwrap_or_default();

    let title = titres
        .get(item_id)
        .cloned()
        .or_else(|| titre_depuis_item_migre(dossier, installation_id))
        .unwrap_or_else(|| artifact_id.clone());

    Some(GameDto {
        id: format!("epic-{artifact_id}"),
        title,
        platform: "Epic".to_string(),
        installed: true,
        last_played_at: None,
        launch_url: Some(format!(
            "com.epicgames.launcher://apps/{artifact_id}?action=launch&silent=true"
        )),
        steam_app_id: None,
        size_on_disk: tailles.get(&artifact_id).copied(),
        install_path: Some(dir.to_string()),
    })
}

/// Les titres affichables, par identifiant d'article.
///
/// `installations.jsonl` ne porte aucun nom lisible : `artifactId` vaut
/// « Fortnite » pour l'un et un identifiant de trente-deux caractères pour le
/// suivant. Le titre vient donc du catalogue que le launcher met en cache.
fn catalogue_v2(dossier: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(contenu) = fs::read_to_string(dossier.join("cache/prod/catalog-cache.json")) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&contenu) else {
        return out;
    };
    let Some(items) = v.get("items").and_then(|x| x.as_object()) else {
        return out;
    };
    for (item_id, entree) in items {
        if let Some(t) = entree
            .get("item")
            .and_then(|i| i.get("title"))
            .and_then(|t| t.as_str())
        {
            out.insert(item_id.clone(), t.to_string());
        }
    }
    out
}

/// Les tailles sur disque, par `artifactId`.
///
/// Le launcher les mesure quand il en a l'occasion, donc le cache est souvent
/// incomplet. Une taille absente n'est pas une erreur : la planète du jeu prend
/// alors la taille par défaut.
fn tailles_v2(dossier: &Path) -> HashMap<String, u64> {
    let mut out = HashMap::new();
    let Ok(contenu) = fs::read_to_string(dossier.join("cache/disk-size-cache.json")) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&contenu) else {
        return out;
    };
    let Some(entrees) = v.get("entries").and_then(|x| x.as_array()) else {
        return out;
    };
    for e in entrees {
        let nom = e
            .get("app_id")
            .and_then(|a| a.get("appName"))
            .and_then(|n| n.as_str());
        // Le cache écrit les octets en nombre flottant.
        let octets = e.get("bytes").and_then(|b| b.as_f64());
        if let (Some(nom), Some(octets)) = (nom, octets) {
            if octets > 0.0 {
                out.insert(nom.to_string(), octets as u64);
            }
        }
    }
    out
}

/// Dernier recours pour le titre : l'ancien `.item` que la migration conserve.
///
/// Le launcher garde sous `import-scan/v1-items/` ce qu'il a repris de la
/// version précédente, nommé d'après l'identifiant d'installation. Cela ne
/// couvre que les jeux migrés, mais c'est précisément quand le cache du
/// catalogue est encore froid qu'on en a besoin.
fn titre_depuis_item_migre(dossier: &Path, installation_id: &str) -> Option<String> {
    if installation_id.is_empty() {
        return None;
    }
    let p = dossier
        .join("import-scan/v1-items")
        .join(format!("{installation_id}.item"));
    let contenu = fs::read_to_string(p).ok()?;
    let v: Value = serde_json::from_str(&contenu).ok()?;
    Some(v.get("DisplayName")?.as_str()?.to_string())
}

// ── Ancien launcher ──────────────────────────────────────────────────────

fn lire_manifestes_v1(manifests_path: &Path) -> Result<Vec<GameDto>, String> {
    let mut jeux = Vec::new();
    let entries = fs::read_dir(manifests_path)
        .map_err(|e| format!("Lecture impossible du dossier des manifestes Epic : {e}"))?;

    for entry in entries {
        let Ok(entry) = entry else { continue };
        let path = entry.path();

        // Traite uniquement les fichiers .item (manifestes de jeux Epic)
        if path.extension().and_then(|e| e.to_str()) != Some("item") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(jeu) = parse_item_file(&content) {
            jeux.push(jeu);
        }
    }
    Ok(jeux)
}

// Parse un fichier .item Epic et retourne un GameDto si c'est un jeu valide et installé
fn parse_item_file(content: &str) -> Option<GameDto> {
    let v: Value = serde_json::from_str(content).ok()?;

    // Filtre : seulement les vraies applications (jeux), exclut les outils et plugins DLC
    if v.get("bIsApplication").and_then(|b| b.as_bool()) != Some(true) {
        return None;
    }

    // Ignore les installations incomplètes ou corrompues
    if v.get("bIsIncompleteInstall").and_then(|b| b.as_bool()) == Some(true) {
        return None;
    }

    let app_name = v.get("AppName")?.as_str()?.to_string();
    let title = v
        .get("DisplayName")
        .and_then(|t| t.as_str())
        .unwrap_or(&app_name)
        .to_string();

    // Vérifie que le dossier d'installation existe vraiment sur le disque
    // (les fichiers .item persistent après désinstallation)
    let install_location = v.get("InstallLocation")?.as_str()?;
    if !std::path::Path::new(install_location).is_dir() {
        return None;
    }

    let size_on_disk = v.get("InstallSize").and_then(|s| s.as_u64());

    Some(GameDto {
        id: format!("epic-{app_name}"),
        title,
        platform: "Epic".to_string(),
        installed: true,
        last_played_at: None,
        // URL de lancement via le protocole com.epicgames.launcher://
        launch_url: Some(format!(
            "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
        )),
        steam_app_id: None,
        size_on_disk,
        install_path: Some(install_location.to_string()),
    })
}

/// Où l'ancien launcher range ses données, d'après le registre puis à défaut.
///
/// `AppDataPath` fait foi quand elle existe : c'est Epic qui l'écrit, et un
/// emplacement personnalisé n'y change rien pour nous. Les deux vues du
/// registre sont lues, le launcher ayant été 32 bits avant d'être 64. Le
/// launcher réécrit, lui, n'écrit plus cette clé du tout.
fn dossier_donnees_v1() -> Option<PathBuf> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for cle in [
        r"SOFTWARE\Epic Games\EpicGamesLauncher",
        r"SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher",
    ] {
        if let Ok(k) = hklm.open_subkey(cle) {
            if let Ok(p) = k.get_value::<String, _>("AppDataPath") {
                let p = PathBuf::from(p.trim());
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
    }

    let programdata =
        std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    let p = PathBuf::from(programdata)
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data");
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

/// Le dossier des manifestes dans un dossier de données Epic.
pub fn manifests_dans(donnees: &Path) -> PathBuf {
    donnees.join("Manifests")
}

/// Distingue les trois cas de l'ancien launcher, pour en dire quelque chose d'exact.
pub fn etat_v1() -> EtatV1 {
    let Some(donnees) = dossier_donnees_v1() else {
        return EtatV1::Absent;
    };
    let manifests = manifests_dans(&donnees);
    if manifests.is_dir() {
        EtatV1::Pret(manifests)
    } else {
        EtatV1::SansManifestes(donnees)
    }
}

/// Les fichiers et dossiers qu'il faut surveiller pour voir un jeu Epic
/// apparaître ou disparaître, dans l'une ou l'autre génération.
pub fn chemins_surveilles() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let EtatV1::Pret(m) = etat_v1() {
        out.push(m);
    }
    // Le dossier plutôt que le fichier : le launcher réécrit
    // `installations.jsonl` en entier, et un remplacement atomique passe par un
    // fichier temporaire puis un renommage, que la surveillance d'un fichier
    // seul ne verrait pas.
    if let Some(d) = dossier_v2() {
        out.push(d);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titres(paires: &[(&str, &str)]) -> HashMap<String, String> {
        paires
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn le_dossier_des_manifestes_pend_au_dossier_de_donnees() {
        let d = PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data");
        assert_eq!(
            manifests_dans(&d),
            PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests")
        );
    }

    #[test]
    fn la_ligne_d_en_tete_n_est_pas_un_jeu() {
        // Première ligne réelle de `installations.jsonl` : elle compte les
        // entrées et ne décrit aucune installation.
        let v: Value =
            serde_json::from_str(r#"{"version":1,"writtenAt":"2026-12-12T14:05:31Z","entries":2}"#)
                .unwrap();
        assert!(entree_v2(&v, Path::new("."), &HashMap::new(), &HashMap::new()).is_none());
    }

    #[test]
    fn une_entree_dont_le_dossier_a_disparu_ne_compte_pas() {
        let v: Value = serde_json::from_str(
            r#"{"installationId":"A","artifactId":"Fortnite","itemId":"i",
                "dir":"C:\\dossier\\qui\\n\\existe\\pas"}"#,
        )
        .unwrap();
        assert!(entree_v2(&v, Path::new("."), &HashMap::new(), &HashMap::new()).is_none());
    }

    #[test]
    fn l_identifiant_et_l_adresse_de_lancement_survivent_a_la_migration() {
        // `artifactId` du nouveau format est l'ancien `AppName`. Les deux
        // générations doivent donc rendre le même identifiant et la même
        // adresse pour un même jeu, sans quoi chacun perdrait ses favoris et
        // ses tags en migrant.
        let dossier = std::env::temp_dir().join("cassini-test-epic-migration");
        let jeu_dir = dossier.join("Kernel Hearts");
        fs::create_dir_all(&jeu_dir).unwrap();
        let chemin = jeu_dir.to_string_lossy().replace('\\', "\\\\");

        let v2: Value = serde_json::from_str(&format!(
            r#"{{"installationId":"AD1","artifactId":"67fce850","itemId":"0f21","dir":"{chemin}"}}"#
        ))
        .unwrap();
        let depuis_v2 = entree_v2(
            &v2,
            &dossier,
            &titres(&[("0f21", "Kernel Hearts")]),
            &HashMap::new(),
        )
        .unwrap();

        let depuis_v1 = parse_item_file(&format!(
            r#"{{"bIsApplication":true,"AppName":"67fce850",
                 "DisplayName":"Kernel Hearts","InstallLocation":"{chemin}"}}"#
        ))
        .unwrap();

        assert_eq!(depuis_v2.id, depuis_v1.id);
        assert_eq!(depuis_v2.launch_url, depuis_v1.launch_url);
        assert_eq!(depuis_v2.title, depuis_v1.title);

        fs::remove_dir_all(&dossier).ok();
    }

    #[test]
    fn le_titre_retombe_sur_l_identifiant_quand_le_catalogue_est_froid() {
        let dossier = std::env::temp_dir().join("cassini-test-epic-froid");
        let jeu_dir = dossier.join("jeu");
        fs::create_dir_all(&jeu_dir).unwrap();
        let chemin = jeu_dir.to_string_lossy().replace('\\', "\\\\");

        let v: Value = serde_json::from_str(&format!(
            r#"{{"installationId":"X","artifactId":"Fortnite","itemId":"inconnu","dir":"{chemin}"}}"#
        ))
        .unwrap();
        let jeu = entree_v2(&v, &dossier, &HashMap::new(), &HashMap::new()).unwrap();
        assert_eq!(jeu.title, "Fortnite");

        fs::remove_dir_all(&dossier).ok();
    }

    #[test]
    fn un_plugin_nest_pas_un_jeu() {
        let item = r#"{
            "bIsApplication": false,
            "AppName": "UE_5.3",
            "InstallLocation": "C:\\"
        }"#;
        assert!(parse_item_file(item).is_none());
    }

    #[test]
    fn une_installation_incomplete_ne_compte_pas() {
        let item = r#"{
            "bIsApplication": true,
            "bIsIncompleteInstall": true,
            "AppName": "Fortnite",
            "InstallLocation": "C:\\"
        }"#;
        assert!(parse_item_file(item).is_none());
    }
}
