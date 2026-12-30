//! Tirer parti du processeur, quel qu'il soit.
//!
//! Tout processeur x86-64 sait calculer sur seize octets d'un coup (SSE2), et Rust l'exige aussi d'un x86 de 32 bits :
//! c'est notre socle. La plupart, depuis 2013, en mènent trente-deux (AVX2), mais un programme compilé pour eux
//! s'arrêterait net sur les autres. Les boucles qui comptent se compilent donc deux fois, et l'on choisit au moment de
//! l'appel : c'est ce que fait `multiversion!`. Le compilateur C de GNU offre la même chose, sous le nom de
//! `target_clones`, et le crate `multiversion` à Rust ; trente lignes évitent ici d'en dépendre.
//!
//! Le résultat est le même des deux côtés, car seule change la largeur des paquets : Rust ne réunit
//! jamais de lui-même un produit et une somme en une seule opération, ce qui ôterait un arrondi, et ne
//! touche pas à l'ordre des additions.
//!
//! Quelques boucles vont plus loin, et s'écrivent à la main pour chaque famille de processeurs : `avx2`
//! et `neon` sont leurs outils. `lanes` mène plusieurs calculs de front quand le compilateur n'y parvient pas,
//! et `inverses` refait les divisions approchées de la référence.

#[cfg(target_feature = "sse2")]
pub(crate) mod avx2;
mod inverses;
mod lanes;
#[cfg(target_arch = "aarch64")]
pub(crate) mod neon;
#[cfg(target_feature = "sse2")]
pub(crate) mod x86;

pub(crate) use inverses::{estimate_tables, rcp_estimate, rcp_newton, rsqrt_estimate};
#[cfg(target_feature = "sse2")]
pub(crate) use lanes::Eight;
pub(crate) use lanes::{BaseLanes, Lanes};

/// Déclare une fonction qui se compile deux fois, derrière un aiguillage :
///
/// ```ignore
/// multiversion! {
///     /// Ce que fait la fonction.
///     fn line(a: &[u8], out: &mut [u8], w: i16) {
///         // le corps, compilé deux fois
///     }
/// }
/// ```
///
/// Ce que le corps appelle n'en profite que s'il lui est incorporé : de petites fonctions, ou marquées
/// `#[inline]`. Une opération sur un pixel, passée en `&impl Fn(...)`, l'est ; une fermeture qui
/// contient toute une boucle ne l'est pas toujours, et mieux vaut alors une fonction.
///
/// Les paramètres génériques sont permis : des types, avec un trait chacun au plus
/// (`<T: Copy, U: Copy>`), des constantes (`<const C: usize>`), ou l'un et l'autre
/// (`<T: Copy, const C: usize>`).
macro_rules! multiversion {
    // Les trois premières règles lisent les paramètres génériques, qui ne s'écrivent pas de la même
    // façon ; la dernière, la seule qui écrive quelque chose, les reçoit tels quels.
    (
        $(#[$m:meta])* $v:vis fn $name:ident <$g:ident: $gb:path, const $c:ident: $ct:ty>
        ($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $body:block
    ) => {
        $crate::simd::multiversion! {
            @ [$(#[$m])* $v fn $name] [<$g: $gb, const $c: $ct>] ($($a: $t),*) [$(-> $r)?] $body
        }
    };
    (
        $(#[$m:meta])* $v:vis fn $name:ident <$(const $c:ident: $ct:ty),+>
        ($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $body:block
    ) => {
        $crate::simd::multiversion! {
            @ [$(#[$m])* $v fn $name] [<$(const $c: $ct),+>] ($($a: $t),*) [$(-> $r)?] $body
        }
    };
    (
        $(#[$m:meta])* $v:vis fn $name:ident $(<$($g:ident $(: $gb:path)?),*>)?
        ($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $body:block
    ) => {
        $crate::simd::multiversion! {
            @ [$(#[$m])* $v fn $name] [$(<$($g $(: $gb)?),*>)?] ($($a: $t),*) [$(-> $r)?] $body
        }
    };
    (@ [$($name:tt)*] [$($generics:tt)*] ($($a:ident: $t:ty),*) [$($returned:tt)*] $body:block) => {
        $($name)* $($generics)* ($($a: $t),*) $($returned)* {
            #[inline(always)]
            fn base $($generics)* ($($a: $t),*) $($returned)* $body
            #[cfg(target_feature = "sse2")]
            {
                #[target_feature(enable = "avx2")]
                fn avx2 $($generics)* ($($a: $t),*) $($returned)* {
                    base($($a),*)
                }
                if std::is_x86_feature_detected!("avx2") {
                    // SAFETY : AVX2 est présent, on vient de le vérifier.
                    return unsafe { avx2($($a),*) };
                }
            }
            base($($a),*)
        }
    };
}
pub(crate) use multiversion;

/// Un nombre à virgule sans sa fraction, comme le processeur l'en prive (cvttps2dq). Il rend le plus
/// petit entier pour ce qui ne tient pas sur 32 bits, quand le `as` de Rust s'arrête au plus grand.
#[inline(always)]
pub(crate) fn truncate(x: f32) -> i32 {
    if x < 2_147_483_648.0 { x as i32 } else { i32::MIN }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La fraction s'en va, vers zéro ; hors de portée, et pour ce qui n'est pas un nombre, le plus
    /// petit entier.
    #[test]
    fn truncate_is_the_instruction() {
        for x in [0.0, 0.99, -0.99, 254.6, -7.5, 2_147_483_520.0, -2_147_483_648.0, 1e12, -1e12, f32::NAN] {
            #[cfg(target_feature = "sse2")]
            #[allow(unused_unsafe)]
            // SAFETY : SSE fait partie du socle.
            let want = unsafe { crate::simd::x86::_mm_cvttss_si32(crate::simd::x86::_mm_set_ss(x)) };
            #[cfg(not(target_feature = "sse2"))]
            let want = if x.abs() <= 2_147_483_648.0 { x as i32 } else { i32::MIN };
            assert_eq!(truncate(x), want, "{x}");
        }
    }
}
