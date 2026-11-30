//! What a blow or a spell was made of, as crawl's messages tell it: the renderer colours the
//! sparks and the light of a hit by its [`Element`], and plays a [`Glow`] on someone a spell
//! touched without a blow.

/// The stuff of a blow: steel, or a brand's or a spell's element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Element {
    #[default]
    Physical,
    Fire,
    Cold,
    Electric,
    Poison,
    Acid,
    /// negative energy: draining, pain, vampirism
    Drain,
    /// holy wrath, smiting
    Holy,
    /// the rest of the magic: magic darts, the air, disruption, radiation
    Magic,
}

/// A spell's mark on someone that is no blow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glow {
    Heal,
    /// haste, might, protection, invisibility, berserk
    Buff,
    /// slow, confusion, paralysis, sleep, fear, petrification
    Debuff,
    /// a blink or a teleport
    Blink,
}
