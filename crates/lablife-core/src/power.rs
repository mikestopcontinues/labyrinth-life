use crate::deck::{
    DeckGenerationConfig, DeckPairError, DeckSpec, GeneratedDeck, RoleCandidate, TileLoop,
    generate_deck,
};
use crate::id::CardId;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PowerSpec {
    pub id: &'static str,
    pub blurb: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[repr(u8)]
pub enum Power {
    Deviance = 0,
    Charm = 1,
    Philosophy = 2,
    Brawn = 3,
    Logic = 4,
    Creativity = 5,
    Wit = 6,
    Greed = 7,
    Luck = 8,
    Gusto = 9,
    KnowHow = 10,
    Command = 11,
    Stealth = 12,
    Faith = 13,
    Curiosity = 14,
    Lust = 15,
}

impl Power {
    pub const ALL: [Self; 16] = [
        Self::Deviance,
        Self::Charm,
        Self::Philosophy,
        Self::Brawn,
        Self::Logic,
        Self::Creativity,
        Self::Wit,
        Self::Greed,
        Self::Luck,
        Self::Gusto,
        Self::KnowHow,
        Self::Command,
        Self::Stealth,
        Self::Faith,
        Self::Curiosity,
        Self::Lust,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn bit(self) -> u16 {
        1u16 << (self as u8)
    }

    #[inline]
    pub const fn is_sabotage(self) -> bool {
        matches!(
            self,
            Self::Charm
                | Self::Command
                | Self::Logic
                | Self::Brawn
                | Self::KnowHow
                | Self::Creativity
                | Self::Deviance
        )
    }

    #[inline]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Deviance => "deviance",
            Self::Charm => "charm",
            Self::Philosophy => "philosophy",
            Self::Brawn => "brawn",
            Self::Logic => "logic",
            Self::Creativity => "creativity",
            Self::Wit => "wit",
            Self::Greed => "greed",
            Self::Luck => "luck",
            Self::Gusto => "gusto",
            Self::KnowHow => "know-how",
            Self::Command => "command",
            Self::Stealth => "stealth",
            Self::Faith => "faith",
            Self::Curiosity => "curiosity",
            Self::Lust => "lust",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "deviance" => Some(Self::Deviance),
            "charm" => Some(Self::Charm),
            "philosophy" => Some(Self::Philosophy),
            "brawn" => Some(Self::Brawn),
            "logic" => Some(Self::Logic),
            "creativity" => Some(Self::Creativity),
            "wit" => Some(Self::Wit),
            "greed" => Some(Self::Greed),
            "luck" => Some(Self::Luck),
            "gusto" => Some(Self::Gusto),
            "know-how" => Some(Self::KnowHow),
            "command" => Some(Self::Command),
            "stealth" => Some(Self::Stealth),
            "faith" => Some(Self::Faith),
            "curiosity" => Some(Self::Curiosity),
            "lust" => Some(Self::Lust),
            _ => None,
        }
    }

    #[inline]
    pub const fn blurb(self) -> &'static str {
        match self {
            Self::Deviance => "swap cards",
            Self::Charm => "reorient other",
            Self::Philosophy => "choose goal",
            Self::Brawn => "move card",
            Self::Logic => "rotate card",
            Self::Creativity => "replace card",
            Self::Wit => "use maze power",
            Self::Greed => "play again",
            Self::Luck => "replace hand",
            Self::Gusto => "move again",
            Self::KnowHow => "remove card",
            Self::Command => "move other",
            Self::Stealth => "take shortcut",
            Self::Faith => "use goal power",
            Self::Curiosity => "reorient self",
            Self::Lust => "use hand power",
        }
    }

    #[inline]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Deviance => {
                "Swap the position of two uninhabited maze cards (and optionally rotate one or both of them)."
            }
            Self::Charm => "Reorient target player's explorer.",
            Self::Philosophy => {
                "Discard your current goal, select a new goal from your hand, then draw a card."
            }
            Self::Brawn => "Move (and optionally rotate) one uninhabited maze card.",
            Self::Logic => "Rotate one uninhabited maze card.",
            Self::Creativity => "Exchange one card in your hand with one uninhabited maze card.",
            Self::Wit => "Use either of the powers of the maze card your explorer inhabits.",
            Self::Greed => {
                "Finish your turn by drawing a card, then draw another card and play a card."
            }
            Self::Luck => "Discard your hand and draw three new cards.",
            Self::Gusto => "Move your explorer forward 5 tiles.",
            Self::KnowHow => "Discard one uninhabited maze card.",
            Self::Command => "Move target player's explorer forward 5 tiles.",
            Self::Stealth => {
                "Take a shortcut through any length unmarked space adjacent to your tile. Score as normal, stop at first path tile."
            }
            Self::Faith => "Use either of your goal card's powers.",
            Self::Curiosity => "Reorient your explorer.",
            Self::Lust => "Use any power from a card in your hand.",
        }
    }

    #[inline]
    pub const fn spec(self) -> PowerSpec {
        PowerSpec {
            id: self.id(),
            blurb: self.blurb(),
            description: self.description(),
        }
    }

    pub fn all_specs() -> Vec<PowerSpec> {
        Self::ALL.iter().map(|p| p.spec()).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CardDef {
    pub id: CardId,
    pub powers: [Power; 2],
    pub tiles: TileLoop,
}

impl CardDef {
    #[inline]
    pub const fn has_power(&self, p: Power) -> bool {
        self.powers[0] as u8 == p as u8 || self.powers[1] as u8 == p as u8
    }

    #[inline]
    pub const fn power_mask(&self) -> u16 {
        self.powers[0].bit() | self.powers[1].bit()
    }
}

/// Resolves a generic `GeneratedDeck` into playable rules-engine `CardDef`s.
pub fn resolve_deck_cards(deck: &GeneratedDeck) -> Result<Arc<[CardDef]>, DeckPairError> {
    let mut out = Vec::with_capacity(deck.cards.len());
    for (idx, c) in deck.cards.iter().enumerate() {
        let expected_id = (idx + 1) as CardId;
        if c.id != expected_id {
            return Err(DeckPairError::NonContiguousCardId {
                expected: expected_id,
                found: c.id,
            });
        }
        let p0 = Power::from_id(&c.powers[0]).ok_or_else(|| DeckPairError::UnknownPowerId {
            power_id: c.powers[0].clone(),
            card_id: c.id,
        })?;
        let p1 = Power::from_id(&c.powers[1]).ok_or_else(|| DeckPairError::UnknownPowerId {
            power_id: c.powers[1].clone(),
            card_id: c.id,
        })?;
        out.push(CardDef {
            id: c.id,
            powers: [p0, p1],
            tiles: c.tiles,
        });
    }
    Ok(Arc::from(out))
}

/// Generates a default 16-power canonical playable deck for headless Rust simulations and training.
pub fn default_canonical_deck(
    seed: &str,
    config: DeckGenerationConfig,
) -> Result<(Arc<[CardDef]>, f64), DeckPairError> {
    let powers: Vec<String> = Power::ALL.iter().map(|p| p.id().to_string()).collect();
    let mut role_pool = Vec::with_capacity(120);
    for i in 0..powers.len() {
        for j in (i + 1)..powers.len() {
            role_pool.push(RoleCandidate {
                id: format!("canon-{i}-{j}"),
                powers: [powers[i].clone(), powers[j].clone()],
                name: format!("{}/{}", powers[i], powers[j]),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: seed.to_string(),
        powers,
        role_pool,
        config,
    })?;
    let delta = deck.power_value_delta;
    let cards = resolve_deck_cards(&deck)?;
    Ok((cards, delta))
}
