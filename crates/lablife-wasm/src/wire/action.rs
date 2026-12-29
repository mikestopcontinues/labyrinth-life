use super::{WireTilePos, coord_key, parse_coord_key, validate_nonzero_card_id, validate_rotation};
use crate::error::WasmResult;
use lablife_core::{CardId, EdgeIdx, Portal};
use lablife_rules::types::{
    ExhaustionChoice, Facing, GameAction, HexCoord, PlayerId, Power, TurnOrderChoice,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireExhaustionModeChoice {
    SuddenDeath,
    Armageddon,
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
    UseAvatarAbility,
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
    PlayCard {
        card_id: CardId,
        coord: HexCoord,
        rotation: EdgeIdx,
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
        facing: Facing,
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
    PowerCreativityMarket {
        hand_card_id: CardId,
        market_card_id: CardId,
    },
    #[serde(rename_all = "camelCase")]
    PowerKnowHow {
        card_key: String,
    },
    #[serde(rename_all = "camelCase")]
    PowerSanctuary {
        protect_perimeter: bool,
    },
    PowerLuck,
    #[serde(rename_all = "camelCase")]
    PowerPhilosophy {
        new_goal_card_id: CardId,
    },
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
    #[serde(rename_all = "camelCase")]
    DraftMarketCard {
        card_id: Option<CardId>,
    },
    #[serde(rename_all = "camelCase")]
    ChooseExhaustion {
        mode: WireExhaustionModeChoice,
    },
    #[serde(rename_all = "camelCase")]
    GreedReinventGoal {
        card_id: CardId,
    },
    PauseMoveToPlay,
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
            GameAction::UseAvatarAbility => Self::UseAvatarAbility,
            GameAction::StepMove { branch } => Self::StepMove { branch },
            GameAction::ChooseVoidGoal { swap_goal } => Self::ChooseVoidGoal { swap_goal },
            GameAction::SelectSwappedGoal { card_id } => Self::SelectSwappedGoal { card_id },
            GameAction::PlayCard {
                card_id,
                coord,
                rotation,
            } => Self::PlayCard {
                card_id,
                coord,
                rotation,
            },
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
            GameAction::PowerCreativityMarket {
                hand_card_id,
                market_card_id,
            } => Self::PowerCreativityMarket {
                hand_card_id,
                market_card_id,
            },
            GameAction::PowerKnowHow { coord } => Self::PowerKnowHow {
                card_key: coord_key(coord),
            },
            GameAction::PowerSanctuary { protect_perimeter } => {
                Self::PowerSanctuary { protect_perimeter }
            }
            GameAction::PowerLuck => Self::PowerLuck,
            GameAction::PowerPhilosophy { new_goal_card_id } => {
                Self::PowerPhilosophy { new_goal_card_id }
            }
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
            GameAction::DraftMarketCard { card_id } => Self::DraftMarketCard { card_id },
            GameAction::ChooseExhaustion { mode } => Self::ChooseExhaustion {
                mode: match mode {
                    ExhaustionChoice::SuddenDeath => WireExhaustionModeChoice::SuddenDeath,
                    ExhaustionChoice::Armageddon => WireExhaustionModeChoice::Armageddon,
                },
            },
            GameAction::GreedReinventGoal { card_id } => Self::GreedReinventGoal { card_id },
            GameAction::PauseMoveToPlay => Self::PauseMoveToPlay,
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
            Self::UseAvatarAbility => GameAction::UseAvatarAbility,
            Self::StepMove { branch } => GameAction::StepMove { branch: *branch },
            Self::ChooseVoidGoal { swap_goal } => GameAction::ChooseVoidGoal {
                swap_goal: *swap_goal,
            },
            Self::SelectSwappedGoal { card_id } => GameAction::SelectSwappedGoal {
                card_id: validate_nonzero_card_id(*card_id, "selectSwappedGoal.cardId")?,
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
            Self::PowerCreativityMarket {
                hand_card_id,
                market_card_id,
            } => GameAction::PowerCreativityMarket {
                hand_card_id: validate_nonzero_card_id(
                    *hand_card_id,
                    "powerCreativityMarket.handCardId",
                )?,
                market_card_id: validate_nonzero_card_id(
                    *market_card_id,
                    "powerCreativityMarket.marketCardId",
                )?,
            },
            Self::PowerKnowHow { card_key } => GameAction::PowerKnowHow {
                coord: parse_coord_key(card_key)?,
            },
            Self::PowerSanctuary { protect_perimeter } => GameAction::PowerSanctuary {
                protect_perimeter: *protect_perimeter,
            },
            Self::PowerLuck => GameAction::PowerLuck,
            Self::PowerPhilosophy { new_goal_card_id } => GameAction::PowerPhilosophy {
                new_goal_card_id: validate_nonzero_card_id(
                    *new_goal_card_id,
                    "powerPhilosophy.newGoalCardId",
                )?,
            },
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
            Self::DraftMarketCard { card_id } => GameAction::DraftMarketCard {
                card_id: match card_id {
                    Some(id) => Some(validate_nonzero_card_id(*id, "draftMarketCard.cardId")?),
                    None => None,
                },
            },
            Self::ChooseExhaustion { mode } => GameAction::ChooseExhaustion {
                mode: match mode {
                    WireExhaustionModeChoice::SuddenDeath => ExhaustionChoice::SuddenDeath,
                    WireExhaustionModeChoice::Armageddon => ExhaustionChoice::Armageddon,
                },
            },
            Self::GreedReinventGoal { card_id } => GameAction::GreedReinventGoal {
                card_id: validate_nonzero_card_id(*card_id, "greedReinventGoal.cardId")?,
            },
            Self::PauseMoveToPlay => GameAction::PauseMoveToPlay,
        })
    }
}
