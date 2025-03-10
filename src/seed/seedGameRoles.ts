// import

import type { DbClient } from 'db';
import type { GameRoleTable, GameRoleInsert, GamePowerSelect } from 'db';
import { indexBy } from 'utils/rambo';

// fns

const createGameRoles = (gamePowers: GamePowerSelect[]): GameRoleInsert[] => {
  const powers = indexBy(gamePowers, p => p.name);

  return [{
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['command'].id,
    name: `the hallball team captain`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['philosophy'].id,
    name: `that pesky social darwinist`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['philosophy'].id,
    name: `an optimistic omniversalist`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['faith'].id,
    name: `a trapped solipsist`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['know-how'].id,
    name: `the housewife-turned-alchemist`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['luck'].id,
    name: `a cellphone cyclist`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['know-how'].id,
    name: `the bombastic bassoonist of the branching brass band`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['deviance'].id,
    name: `the self-righteous emperor of the western quadrangle`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['wit'].id,
    name: `an esoteric character`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['know-how'].id,
    name: `a miserly entrepreneur`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['lust'].id,
    name: `daddy's little girl`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['wit'].id,
    name: `the screenwriter of "three men and a lab rat"`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['creativity'].id,
    name: `the beloved author of "gingerbread hallways"`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['stealth'].id,
    name: `a cleaning lady with something to hide`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['philosophy'].id,
    name: `a seminar conductor`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['know-how'].id,
    name: `a jack of all trades`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['stealth'].id,
    name: `the secret gardener`,
  }, {
    canon: true,
    power_1_id: powers['lust'].id,
    power_2_id: powers['philosophy'].id,
    name: `jeff, the hedonist`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['know-how'].id,
    name: `an unharnessed hypnotist`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['deviance'].id,
    name: `an acolyte of the exit-seekers society`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['philosophy'].id,
    name: `the hermit`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['wit'].id,
    name: `a pyramid schemer`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['stealth'].id,
    name: `one lonely lab rat`,
  }, {
    canon: true,
    power_1_id: powers['lust'].id,
    power_2_id: powers['wit'].id,
    name: `manny, the sweet-talking barfly`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['lust'].id,
    name: `the last mysogynist standing`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['stealth'].id,
    name: `somone you don't want to mess with`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['deviance'].id,
    name: `the oddly romantic proprietor of the local vomitarium`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['know-how'].id,
    name: `a landscape photographer`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['lust'].id,
    name: `an amorous anime animator`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['lust'].id,
    name: `a sexy lesbian wiccan`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['philosophy'].id,
    name: `a social catalyst`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['curiosity'].id,
    name: `the dreaming child`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['luck'].id,
    name: `an indie film god`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['wit'].id,
    name: `the cantankerous creator of the perfect comeback`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['lust'].id,
    name: `miss bulba smellons`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['luck'].id,
    name: `a fortune-cookie fortune-teller`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['curiosity'].id,
    name: `any given monkey`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['greed'].id,
    name: `your lovable accountant`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['creativity'].id,
    name: `a truly original elvis impersonator`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['logic'].id,
    name: `the neologician`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['logic'].id,
    name: `a generic scientist`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['stealth'].id,
    name: `an honorary member of the new knights templar`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['luck'].id,
    name: `the lost miner`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['command'].id,
    name: `the charming, young host of "whose maze is this anyway?`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['faith'].id,
    name: `the tunnel visionary`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['stealth'].id,
    name: `a mischievous midget`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['wit'].id,
    name: `the life of the party`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['philosophy'].id,
    name: `the epistemology professor at l.l.u.`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['charm'].id,
    name: `a paper-towel spokesman`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['luck'].id,
    name: `the mayor (by default)`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['stealth'].id,
    name: `a hit and run muralist`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['know-how'].id,
    name: `the pasty webmaster of nodebone.org`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['wit'].id,
    name: `the singing scarecrow`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['stealth'].id,
    name: `a goofy derelict`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['greed'].id,
    name: `the ceo of n.a.s.t.y. & sons`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['wit'].id,
    name: `the right-wing tour guide of the leftward province`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['greed'].id,
    name: `a cross-dressing banker`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['luck'].id,
    name: `a cat with three more`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['philosophy'].id,
    name: `a dodecadent aesthetic`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['logic'].id,
    name: `pioneer of the right-hand rule`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['greed'].id,
    name: `the oft-begrudged mechanic`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['gusto'].id,
    name: `a flamboyant lotion salesperson`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['stealth'].id,
    name: `the manipulative socialite`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['lust'].id,
    name: `a delightful dominatrix`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['gusto'].id,
    name: `the wayward planeswalker`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['philosophy'].id,
    name: `a confounded cosmologist`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['wit'].id,
    name: `everyone's favorite uncle`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['wit'].id,
    name: `an overly polite rapper`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['greed'].id,
    name: `a positive energy bogart`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['gusto'].id,
    name: `the adventure capitalist`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['luck'].id,
    name: `smiley, the leprechaun`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['lust'].id,
    name: `a feisty marriage counselor`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['logic'].id,
    name: `brawntown's brackish vice-comptroller`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['greed'].id,
    name: `a stealer of candy from babies`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['logic'].id,
    name: `the fallacy expert at mazeman industries`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['logic'].id,
    name: `a particular kind of pathologist`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['luck'].id,
    name: `an unaccountably morose game theorist`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['lust'].id,
    name: `a stranger with candy`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['gusto'].id,
    name: `a moustache-twiddling villain`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['philosophy'].id,
    name: `the eccentric vigilante with an eye for the greater good`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['know-how'].id,
    name: `a legally-blind prophet`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['lust'].id,
    name: `the bragging adulterer`,
  }, {
    canon: true,
    power_1_id: powers['philosophy'].id,
    power_2_id: powers['stealth'].id,
    name: `a stealthy philosopher`,
  }, {
    canon: true,
    power_1_id: powers['philosophy'].id,
    power_2_id: powers['wit'].id,
    name: `an incorrigibly verbose sophist`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['wit'].id,
    name: `a wise-cracking carpenter`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['logic'].id,
    name: `a frustratingly convincing friend`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['lust'].id,
    name: `don wannabe, the not-so-chaste`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['gusto'].id,
    name: `an assistant scout master of the junior maze explorers`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['luck'].id,
    name: `a bullet-dodging desperado`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['stealth'].id,
    name: `secretly, the richest woman in old mazonia`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['creativity'].id,
    name: `the official sculptor laureate of mazeton, new mazeland`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['luck'].id,
    name: `heir to the throne of labyritononstantonopolis`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['stealth'].id,
    name: `an old-school puppet master`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['greed'].id,
    name: `a seasoned treasure-hunter`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['philosophy'].id,
    name: `someone else's conscience`,
  }, {
    canon: true,
    power_1_id: powers['lust'].id,
    power_2_id: powers['stealth'].id,
    name: `a kiss-stealing second grader`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['curiosity'].id,
    name: `rocko, bouncer with a dream`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['faith'].id,
    name: `the witch-burning crusader`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['wit'].id,
    name: `a church-basement cheerleader`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['stealth'].id,
    name: `theseus paparazzo`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['lust'].id,
    name: `the backstage buttress`,
  }, {
    canon: true,
    power_1_id: powers['stealth'].id,
    power_2_id: powers['wit'].id,
    name: `just another sarcastic jerk`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['deviance'].id,
    name: `a shadow government strong-arm`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['faith'].id,
    name: `a mutton-chopped reverend`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['logic'].id,
    name: `the stoic captain that would send you to your death`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['gusto'].id,
    name: `a pacifist conquistador`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['luck'].id,
    name: `seamus, the shamelessly swaggering swashbuckler`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['wit'].id,
    name: `the red-handed trickster with a sheepish grin`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['faith'].id,
    name: `the maze pope`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['deviance'].id,
    name: `the sued bard`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['gusto'].id,
    name: `one of those emotional art teachers`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['lust'].id,
    name: `a sentient can of whipped cream`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['logic'].id,
    name: `one really determined mailman`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['philosophy'].id,
    name: `the creator of labyrinth life`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['gusto'].id,
    name: `minotaur jackson`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['know-how'].id,
    name: `the plumber prom-queen`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['philosophy'].id,
    name: `the discontiguous popularist of critical maze theory`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['curiosity'].id,
    name: `founder of the marcos and seeker of the polos`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['faith'].id,
    name: `the asinine futilitarian`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['logic'].id,
    name: `the renegade robot with a master plan`,
  }].map((raw): GameRoleInsert => {
    if (raw.power_1_id > raw.power_2_id) {
      [raw.power_1_id, raw.power_2_id] = [raw.power_2_id, raw.power_1_id];
    }

    return raw;
  });
};

// export

export const seedGameRoles = async (
  db: DbClient,
  table: GameRoleTable,
  gamePowers: GamePowerSelect[],
) => {
  return db.insert(table)
    .values(createGameRoles(gamePowers))
    .returning();
};
