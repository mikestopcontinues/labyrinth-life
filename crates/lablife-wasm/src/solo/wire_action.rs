use crate::error::WasmResult;
use crate::wire::{WireTilePos, validate_nonzero_card_id, validate_rotation, validate_world_edge};
use lablife_core::{CardId, EdgeIdx, HexCoord, Portal};
use lablife_rules::types::Facing;
use lablife_rules::types::Power;
use lablife_solo::types::{SoloAction, SoloActor};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloActor {
    Primary,
    Partner,
    Hunter { index: u8 },
    Rival,
    Patron,
}

impl WireSoloActor {
    pub const fn from_core(a: SoloActor) -> Self {
        match a {
            SoloActor::Primary => Self::Primary,
            SoloActor::Partner => Self::Partner,
            SoloActor::Hunter(index) => Self::Hunter { index },
            SoloActor::Rival => Self::Rival,
            SoloActor::Patron => Self::Patron,
        }
    }

    pub const fn to_core(self) -> SoloActor {
        match self {
            Self::Primary => SoloActor::Primary,
            Self::Partner => SoloActor::Partner,
            Self::Hunter { index } => SoloActor::Hunter(index),
            Self::Rival => SoloActor::Rival,
            Self::Patron => SoloActor::Patron,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloAction {
    ChooseLead {
        primary: bool,
    },
    #[serde(rename_all = "camelCase")]
    ChooseTurnOrder {
        play_first: bool,
    },
    #[serde(rename_all = "camelCase")]
    PlayCard {
        card_id: CardId,
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    PassSealedPlacement,
    ChoosePower {
        power: Power,
    },
    DeclinePower,
    PowerFizzle,
    #[serde(rename_all = "camelCase")]
    StepMove {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        branch: Option<Portal>,
    },
    #[serde(rename_all = "camelCase")]
    ChooseSwapGoal {
        swap: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        card_id: Option<CardId>,
    },
    #[serde(rename_all = "camelCase")]
    DiscardLuckCard {
        card_id: CardId,
    },
    PowerCuriosity {
        facing: Facing,
    },
    PowerCharmPawn {
        target: WireSoloActor,
        facing: Facing,
    },
    #[serde(rename_all = "camelCase")]
    PowerCharmHunterDir {
        hunter_idx: u8,
        edge: EdgeIdx,
    },
    PowerCharmRivalBounce,
    PowerGusto,
    PowerCommandPawn {
        target: WireSoloActor,
    },
    PowerCommandSprint,
    #[serde(rename_all = "camelCase")]
    PowerCommandRivalPlace {
        slot: u8,
        swap_others: bool,
    },
    PowerStealth {
        dest: WireTilePos,
        facing: Facing,
    },
    PowerLogic {
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    PowerBrawn {
        from: HexCoord,
        to: HexCoord,
        rotation: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    PowerDeviance {
        coord_a: HexCoord,
        coord_b: HexCoord,
        rotation_a: EdgeIdx,
        rotation_b: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    PowerCreativity {
        hand_card_id: CardId,
        target: HexCoord,
        rotation: EdgeIdx,
    },
    PowerKnowHow {
        coord: HexCoord,
    },
    PowerSanctuary,
    PowerLuck,
    #[serde(rename_all = "camelCase")]
    PowerPhilosophy {
        hand_card_id: CardId,
        slot: u8,
    },
    PowerFaith {
        power: Power,
    },
    PowerWit {
        power: Power,
    },
    PowerGreed,
    #[serde(rename_all = "camelCase")]
    PowerLust {
        hand_card_id: CardId,
        power: Power,
    },
}

impl WireSoloAction {
    pub fn from_core(a: SoloAction) -> Self {
        match a {
            SoloAction::ChooseLead { primary } => Self::ChooseLead { primary },
            SoloAction::ChooseTurnOrder { play_first } => Self::ChooseTurnOrder { play_first },
            SoloAction::PlayCard {
                card_id,
                coord,
                rotation,
            } => Self::PlayCard {
                card_id,
                coord,
                rotation,
            },
            SoloAction::PassSealedPlacement => Self::PassSealedPlacement,
            SoloAction::ChoosePower { power } => Self::ChoosePower { power },
            SoloAction::DeclinePower => Self::DeclinePower,
            SoloAction::PowerFizzle => Self::PowerFizzle,
            SoloAction::StepMove { branch } => Self::StepMove { branch },
            SoloAction::ChooseSwapGoal { swap, card_id } => Self::ChooseSwapGoal { swap, card_id },
            SoloAction::DiscardLuckCard { card_id } => Self::DiscardLuckCard { card_id },
            SoloAction::PowerCuriosity { facing } => Self::PowerCuriosity { facing },
            SoloAction::PowerCharmPawn { target, facing } => Self::PowerCharmPawn {
                target: WireSoloActor::from_core(target),
                facing,
            },
            SoloAction::PowerCharmHunterDir { hunter_idx, edge } => {
                Self::PowerCharmHunterDir { hunter_idx, edge }
            }
            SoloAction::PowerCharmRivalBounce => Self::PowerCharmRivalBounce,
            SoloAction::PowerGusto => Self::PowerGusto,
            SoloAction::PowerCommandPawn { target } => Self::PowerCommandPawn {
                target: WireSoloActor::from_core(target),
            },
            SoloAction::PowerCommandSprint => Self::PowerCommandSprint,
            SoloAction::PowerCommandRivalPlace { slot, swap_others } => {
                Self::PowerCommandRivalPlace { slot, swap_others }
            }
            SoloAction::PowerStealth { dest, facing } => Self::PowerStealth {
                dest: WireTilePos::from_core(dest),
                facing,
            },
            SoloAction::PowerLogic { coord, rotation } => Self::PowerLogic { coord, rotation },
            SoloAction::PowerBrawn { from, to, rotation } => {
                Self::PowerBrawn { from, to, rotation }
            }
            SoloAction::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            } => Self::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            },
            SoloAction::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            } => Self::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            },
            SoloAction::PowerKnowHow { coord } => Self::PowerKnowHow { coord },
            SoloAction::PowerSanctuary => Self::PowerSanctuary,
            SoloAction::PowerLuck => Self::PowerLuck,
            SoloAction::PowerPhilosophy { hand_card_id, slot } => {
                Self::PowerPhilosophy { hand_card_id, slot }
            }
            SoloAction::PowerFaith { power } => Self::PowerFaith { power },
            SoloAction::PowerWit { power } => Self::PowerWit { power },
            SoloAction::PowerGreed => Self::PowerGreed,
            SoloAction::PowerLust {
                hand_card_id,
                power,
            } => Self::PowerLust {
                hand_card_id,
                power,
            },
        }
    }

    pub fn to_core(&self) -> WasmResult<SoloAction> {
        Ok(match *self {
            Self::ChooseLead { primary } => SoloAction::ChooseLead { primary },
            Self::ChooseTurnOrder { play_first } => SoloAction::ChooseTurnOrder { play_first },
            Self::PlayCard {
                card_id,
                coord,
                rotation,
            } => SoloAction::PlayCard {
                card_id: validate_nonzero_card_id(card_id, "soloAction.cardId")?,
                coord,
                rotation: validate_rotation(rotation, "soloAction.rotation")?,
            },
            Self::PassSealedPlacement => SoloAction::PassSealedPlacement,
            Self::ChoosePower { power } => SoloAction::ChoosePower { power },
            Self::DeclinePower => SoloAction::DeclinePower,
            Self::PowerFizzle => SoloAction::PowerFizzle,
            Self::StepMove { branch } => SoloAction::StepMove { branch },
            Self::ChooseSwapGoal { swap, card_id } => SoloAction::ChooseSwapGoal {
                swap,
                card_id: card_id
                    .map(|id| validate_nonzero_card_id(id, "soloAction.cardId"))
                    .transpose()?,
            },
            Self::DiscardLuckCard { card_id } => SoloAction::DiscardLuckCard {
                card_id: validate_nonzero_card_id(card_id, "soloAction.cardId")?,
            },
            Self::PowerCuriosity { facing } => SoloAction::PowerCuriosity { facing },
            Self::PowerCharmPawn { target, facing } => SoloAction::PowerCharmPawn {
                target: target.to_core(),
                facing,
            },
            Self::PowerCharmHunterDir { hunter_idx, edge } => SoloAction::PowerCharmHunterDir {
                hunter_idx,
                edge: validate_world_edge(edge, "soloAction.edge")?,
            },
            Self::PowerCharmRivalBounce => SoloAction::PowerCharmRivalBounce,
            Self::PowerGusto => SoloAction::PowerGusto,
            Self::PowerCommandPawn { target } => SoloAction::PowerCommandPawn {
                target: target.to_core(),
            },
            Self::PowerCommandSprint => SoloAction::PowerCommandSprint,
            Self::PowerCommandRivalPlace { slot, swap_others } => {
                SoloAction::PowerCommandRivalPlace { slot, swap_others }
            }
            Self::PowerStealth { ref dest, facing } => SoloAction::PowerStealth {
                dest: dest.to_core()?,
                facing,
            },
            Self::PowerLogic { coord, rotation } => SoloAction::PowerLogic {
                coord,
                rotation: validate_rotation(rotation, "soloAction.rotation")?,
            },
            Self::PowerBrawn { from, to, rotation } => SoloAction::PowerBrawn {
                from,
                to,
                rotation: validate_rotation(rotation, "soloAction.rotation")?,
            },
            Self::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            } => SoloAction::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a: validate_rotation(rotation_a, "soloAction.rotationA")?,
                rotation_b: validate_rotation(rotation_b, "soloAction.rotationB")?,
            },
            Self::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            } => SoloAction::PowerCreativity {
                hand_card_id: validate_nonzero_card_id(hand_card_id, "soloAction.handCardId")?,
                target,
                rotation: validate_rotation(rotation, "soloAction.rotation")?,
            },
            Self::PowerKnowHow { coord } => SoloAction::PowerKnowHow { coord },
            Self::PowerSanctuary => SoloAction::PowerSanctuary,
            Self::PowerLuck => SoloAction::PowerLuck,
            Self::PowerPhilosophy { hand_card_id, slot } => SoloAction::PowerPhilosophy {
                hand_card_id: validate_nonzero_card_id(hand_card_id, "soloAction.handCardId")?,
                slot,
            },
            Self::PowerFaith { power } => SoloAction::PowerFaith { power },
            Self::PowerWit { power } => SoloAction::PowerWit { power },
            Self::PowerGreed => SoloAction::PowerGreed,
            Self::PowerLust {
                hand_card_id,
                power,
            } => SoloAction::PowerLust {
                hand_card_id: validate_nonzero_card_id(hand_card_id, "soloAction.handCardId")?,
                power,
            },
        })
    }
}
