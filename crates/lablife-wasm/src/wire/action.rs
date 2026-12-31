use super::{WireTilePos, coord_key, parse_coord_key, validate_nonzero_card_id, validate_rotation};
use crate::error::WasmResult;
use lablife_core::{CardId, EdgeIdx, Portal};
use lablife_rules::types::{
    Facing, GameAction, HexCoord, PlayerId, Power, SanctuaryTarget, TurnOrderChoice,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSanctuaryTarget {
    None,
    Perimeter,
    #[serde(rename_all = "camelCase")]
    Card {
        card_id: CardId,
    },
}

impl WireSanctuaryTarget {
    pub const fn from_core(t: SanctuaryTarget) -> Self {
        match t {
            SanctuaryTarget::None => Self::None,
            SanctuaryTarget::Perimeter => Self::Perimeter,
            SanctuaryTarget::Card(card_id) => Self::Card { card_id },
        }
    }

    pub fn to_core(self) -> WasmResult<SanctuaryTarget> {
        Ok(match self {
            Self::None => SanctuaryTarget::None,
            Self::Perimeter => SanctuaryTarget::Perimeter,
            Self::Card { card_id } => {
                SanctuaryTarget::Card(validate_nonzero_card_id(card_id, "powerSanctuary.cardId")?)
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireGameAction {
    #[serde(rename_all = "camelCase")]
    SetupGoal {
        card_id: CardId,
    },
    #[serde(rename_all = "camelCase")]
    SetupPlace {
        card_id: CardId,
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    SetupExplorer {
        pos: WireTilePos,
        facing: Facing,
    },
    #[serde(rename_all = "camelCase")]
    ChooseTurnOrder {
        order: TurnOrderChoice,
    },
    #[serde(rename_all = "camelCase")]
    StepMove {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        branch: Option<Portal>,
    },
    #[serde(rename_all = "camelCase")]
    ChooseVoidGoal {
        swap_goal: bool,
    },
    #[serde(rename_all = "camelCase")]
    SelectSwappedGoal {
        card_id: CardId,
    },
    #[serde(rename_all = "camelCase")]
    PickGoalFromHand {
        card_id: CardId,
    },
    #[serde(rename_all = "camelCase")]
    PlayCard {
        card_id: CardId,
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    GreedReinventGoal {
        card_id: CardId,
    },
    #[serde(rename_all = "camelCase")]
    ChoosePower {
        power: Power,
    },
    DeclinePower,
    PowerFizzle,
    #[serde(rename_all = "camelCase")]
    PowerCuriosity {
        facing: Facing,
    },
    #[serde(rename_all = "camelCase")]
    PowerCharm {
        target_player_id: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        facing: Option<Facing>,
    },
    #[serde(rename_all = "camelCase")]
    CharmSwapCards {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        own_card_id: Option<CardId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        target_card_id: Option<CardId>,
    },
    PowerGusto,
    #[serde(rename_all = "camelCase")]
    PowerCommand {
        target_player_id: PlayerId,
    },
    #[serde(rename_all = "camelCase")]
    PowerStealth {
        dest: WireTilePos,
        facing: Facing,
    },
    #[serde(rename_all = "camelCase")]
    PowerLogic {
        card_key: String,
        rotation: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    PowerBrawn {
        from_key: String,
        to_coord: HexCoord,
        rotation: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    PowerDeviance {
        key_a: String,
        key_b: String,
        rotation_a: EdgeIdx,
        rotation_b: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    PowerCreativity {
        hand_card_id: CardId,
        target_key: String,
        rotation: EdgeIdx,
    },
    #[serde(rename_all = "camelCase")]
    PowerKnowHow {
        card_key: String,
    },
    #[serde(rename_all = "camelCase")]
    PowerSanctuary {
        protect_self: bool,
        target: WireSanctuaryTarget,
    },
    PowerLuck,
    PowerPhilosophy,
    #[serde(rename_all = "camelCase")]
    PowerFaith {
        power: Power,
    },
    #[serde(rename_all = "camelCase")]
    PowerWit {
        power: Power,
    },
    PowerGreed,
    #[serde(rename_all = "camelCase")]
    PowerLust {
        hand_card_id: CardId,
        power: Power,
    },
    #[serde(rename_all = "camelCase")]
    DiscardHandCard {
        card_id: CardId,
    },
}

impl WireGameAction {
    pub fn from_core(a: GameAction) -> Self {
        match a {
            GameAction::SetupGoal { card_id } => Self::SetupGoal { card_id },
            GameAction::SetupPlace {
                card_id,
                coord,
                rotation,
            } => Self::SetupPlace {
                card_id,
                coord,
                rotation,
            },
            GameAction::SetupExplorer { pos, facing } => Self::SetupExplorer {
                pos: WireTilePos::from_core(pos),
                facing,
            },
            GameAction::ChooseTurnOrder { order } => Self::ChooseTurnOrder { order },
            GameAction::StepMove { branch } => Self::StepMove { branch },
            GameAction::ChooseVoidGoal { swap_goal } => Self::ChooseVoidGoal { swap_goal },
            GameAction::SelectSwappedGoal { card_id } => Self::SelectSwappedGoal { card_id },
            GameAction::PickGoalFromHand { card_id } => Self::PickGoalFromHand { card_id },
            GameAction::PlayCard {
                card_id,
                coord,
                rotation,
            } => Self::PlayCard {
                card_id,
                coord,
                rotation,
            },
            GameAction::GreedReinventGoal { card_id } => Self::GreedReinventGoal { card_id },
            GameAction::ChoosePower { power } => Self::ChoosePower { power },
            GameAction::DeclinePower => Self::DeclinePower,
            GameAction::PowerFizzle => Self::PowerFizzle,
            GameAction::PowerCuriosity { facing } => Self::PowerCuriosity { facing },
            GameAction::PowerCharm {
                target_player_id,
                facing,
            } => Self::PowerCharm {
                target_player_id,
                facing,
            },
            GameAction::CharmSwapCards {
                own_card_id,
                target_card_id,
            } => Self::CharmSwapCards {
                own_card_id,
                target_card_id,
            },
            GameAction::PowerGusto => Self::PowerGusto,
            GameAction::PowerCommand { target_player_id } => {
                Self::PowerCommand { target_player_id }
            }
            GameAction::PowerStealth { dest, facing } => Self::PowerStealth {
                dest: WireTilePos::from_core(dest),
                facing,
            },
            GameAction::PowerLogic { coord, rotation } => Self::PowerLogic {
                card_key: coord_key(coord),
                rotation,
            },
            GameAction::PowerBrawn { from, to, rotation } => Self::PowerBrawn {
                from_key: coord_key(from),
                to_coord: to,
                rotation,
            },
            GameAction::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            } => Self::PowerDeviance {
                key_a: coord_key(coord_a),
                key_b: coord_key(coord_b),
                rotation_a,
                rotation_b,
            },
            GameAction::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            } => Self::PowerCreativity {
                hand_card_id,
                target_key: coord_key(target),
                rotation,
            },
            GameAction::PowerKnowHow { coord } => Self::PowerKnowHow {
                card_key: coord_key(coord),
            },
            GameAction::PowerSanctuary {
                protect_self,
                target,
            } => Self::PowerSanctuary {
                protect_self,
                target: WireSanctuaryTarget::from_core(target),
            },
            GameAction::PowerLuck => Self::PowerLuck,
            GameAction::PowerPhilosophy => Self::PowerPhilosophy,
            GameAction::PowerFaith { power } => Self::PowerFaith { power },
            GameAction::PowerWit { power } => Self::PowerWit { power },
            GameAction::PowerGreed => Self::PowerGreed,
            GameAction::PowerLust {
                hand_card_id,
                power,
            } => Self::PowerLust {
                hand_card_id,
                power,
            },
            GameAction::DiscardHandCard { card_id } => Self::DiscardHandCard { card_id },
        }
    }

    pub fn to_core(&self) -> WasmResult<GameAction> {
        Ok(match self {
            Self::SetupGoal { card_id } => GameAction::SetupGoal {
                card_id: validate_nonzero_card_id(*card_id, "setupGoal.cardId")?,
            },
            Self::SetupPlace {
                card_id,
                coord,
                rotation,
            } => GameAction::SetupPlace {
                card_id: validate_nonzero_card_id(*card_id, "setupPlace.cardId")?,
                coord: *coord,
                rotation: validate_rotation(*rotation, "setupPlace.rotation")?,
            },
            Self::SetupExplorer { pos, facing } => GameAction::SetupExplorer {
                pos: pos.to_core()?,
                facing: *facing,
            },
            Self::ChooseTurnOrder { order } => GameAction::ChooseTurnOrder { order: *order },
            Self::StepMove { branch } => GameAction::StepMove { branch: *branch },
            Self::ChooseVoidGoal { swap_goal } => GameAction::ChooseVoidGoal {
                swap_goal: *swap_goal,
            },
            Self::SelectSwappedGoal { card_id } => GameAction::SelectSwappedGoal {
                card_id: validate_nonzero_card_id(*card_id, "selectSwappedGoal.cardId")?,
            },
            Self::PickGoalFromHand { card_id } => GameAction::PickGoalFromHand {
                card_id: validate_nonzero_card_id(*card_id, "pickGoalFromHand.cardId")?,
            },
            Self::PlayCard {
                card_id,
                coord,
                rotation,
            } => GameAction::PlayCard {
                card_id: validate_nonzero_card_id(*card_id, "playCard.cardId")?,
                coord: *coord,
                rotation: validate_rotation(*rotation, "playCard.rotation")?,
            },
            Self::GreedReinventGoal { card_id } => GameAction::GreedReinventGoal {
                card_id: validate_nonzero_card_id(*card_id, "greedReinventGoal.cardId")?,
            },
            Self::ChoosePower { power } => GameAction::ChoosePower { power: *power },
            Self::DeclinePower => GameAction::DeclinePower,
            Self::PowerFizzle => GameAction::PowerFizzle,
            Self::PowerCuriosity { facing } => GameAction::PowerCuriosity { facing: *facing },
            Self::PowerCharm {
                target_player_id,
                facing,
            } => GameAction::PowerCharm {
                target_player_id: *target_player_id,
                facing: *facing,
            },
            Self::CharmSwapCards {
                own_card_id,
                target_card_id,
            } => GameAction::CharmSwapCards {
                own_card_id: own_card_id
                    .map(|id| validate_nonzero_card_id(id, "charmSwapCards.ownCardId"))
                    .transpose()?,
                target_card_id: target_card_id
                    .map(|id| validate_nonzero_card_id(id, "charmSwapCards.targetCardId"))
                    .transpose()?,
            },
            Self::PowerGusto => GameAction::PowerGusto,
            Self::PowerCommand { target_player_id } => GameAction::PowerCommand {
                target_player_id: *target_player_id,
            },
            Self::PowerStealth { dest, facing } => GameAction::PowerStealth {
                dest: dest.to_core()?,
                facing: *facing,
            },
            Self::PowerLogic { card_key, rotation } => GameAction::PowerLogic {
                coord: parse_coord_key(card_key)?,
                rotation: validate_rotation(*rotation, "powerLogic.rotation")?,
            },
            Self::PowerBrawn {
                from_key,
                to_coord,
                rotation,
            } => GameAction::PowerBrawn {
                from: parse_coord_key(from_key)?,
                to: *to_coord,
                rotation: validate_rotation(*rotation, "powerBrawn.rotation")?,
            },
            Self::PowerDeviance {
                key_a,
                key_b,
                rotation_a,
                rotation_b,
            } => GameAction::PowerDeviance {
                coord_a: parse_coord_key(key_a)?,
                coord_b: parse_coord_key(key_b)?,
                rotation_a: validate_rotation(*rotation_a, "powerDeviance.rotationA")?,
                rotation_b: validate_rotation(*rotation_b, "powerDeviance.rotationB")?,
            },
            Self::PowerCreativity {
                hand_card_id,
                target_key,
                rotation,
            } => GameAction::PowerCreativity {
                hand_card_id: validate_nonzero_card_id(
                    *hand_card_id,
                    "powerCreativity.handCardId",
                )?,
                target: parse_coord_key(target_key)?,
                rotation: validate_rotation(*rotation, "powerCreativity.rotation")?,
            },
            Self::PowerKnowHow { card_key } => GameAction::PowerKnowHow {
                coord: parse_coord_key(card_key)?,
            },
            Self::PowerSanctuary {
                protect_self,
                target,
            } => GameAction::PowerSanctuary {
                protect_self: *protect_self,
                target: target.to_core()?,
            },
            Self::PowerLuck => GameAction::PowerLuck,
            Self::PowerPhilosophy => GameAction::PowerPhilosophy,
            Self::PowerFaith { power } => GameAction::PowerFaith { power: *power },
            Self::PowerWit { power } => GameAction::PowerWit { power: *power },
            Self::PowerGreed => GameAction::PowerGreed,
            Self::PowerLust {
                hand_card_id,
                power,
            } => GameAction::PowerLust {
                hand_card_id: validate_nonzero_card_id(*hand_card_id, "powerLust.handCardId")?,
                power: *power,
            },
            Self::DiscardHandCard { card_id } => GameAction::DiscardHandCard {
                card_id: validate_nonzero_card_id(*card_id, "discardHandCard.cardId")?,
            },
        })
    }
}
