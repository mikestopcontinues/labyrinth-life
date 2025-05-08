// import

import type { GameRoleInsert, GamePowerSelect } from 'db';
import { indexBy } from 'utils/rambo';

// fns

export const createGameRoles = (
  gamePowers: GamePowerSelect[]
): GameRoleInsert[] => {
  const powers = indexBy(gamePowers, p => p.name);

  return [{
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['command'].id,
    name: `the hallball \nteam captain`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['philosophy'].id,
    name: `that pesky \nsocial \ndarwinist`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['philosophy'].id,
    name: `an optimistic \nomniversalist`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['faith'].id,
    name: `a trapped \nsolipsist`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['know-how'].id,
    name: `the \nhousewife-\nturned-\nalchemist`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['luck'].id,
    name: `a cellphone \ncyclist`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['know-how'].id,
    name: `the \nbombastic \nbassoonist of \nthe branching \nbrass band`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['deviance'].id,
    name: `the \nself-righteous \nemperor of \nthe western \nquadrangle`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['wit'].id,
    name: `an \nesoteric \ncharacter`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['know-how'].id,
    name: `a miserly \nentrepreneur`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['lust'].id,
    name: `daddy's \nlittle girl`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['wit'].id,
    name: `the original \nscreenwriter of \n"three men \nand a lab rat"`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['creativity'].id,
    name: `the beloved \nauthor of \n"gingerbread \nhallways"`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['stealth'].id,
    name: `a \ncleaning \nlady with \nsomething \nto hide`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['philosophy'].id,
    name: `a seminar \nconductor`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['know-how'].id,
    name: `a \njack of all \ntrades`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['stealth'].id,
    name: `the \nsecret \ngardener`,
  }, {
    canon: true,
    power_1_id: powers['lust'].id,
    power_2_id: powers['philosophy'].id,
    name: `jeff, the \nhedonist`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['know-how'].id,
    name: `an \nunharnessed \nhypnotist`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['deviance'].id,
    name: `an acolyte \nof the \nexit-seekers \nsociety`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['philosophy'].id,
    name: `the \nhermit`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['wit'].id,
    name: `a \npyramid \nschemer`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['stealth'].id,
    name: `one \nlonely \nlab rat`,
  }, {
    canon: true,
    power_1_id: powers['lust'].id,
    power_2_id: powers['wit'].id,
    name: `manny, the \nsweet-talking \nbarfly`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['lust'].id,
    name: `the last \nmysogynist \nstanding`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['stealth'].id,
    name: `someone \nyou don't \nwant to \nmess with`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['deviance'].id,
    name: `the oddly \nromantic \nproprietor \nof the local \nvomitarium`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['know-how'].id,
    name: `a landscape \nphotographer`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['lust'].id,
    name: `an \namorous \nanime \nanimator`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['lust'].id,
    name: `a sexy \nlesbian \nwiccan`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['philosophy'].id,
    name: `a \nsocial \ncatalyst`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['curiosity'].id,
    name: `the \ndreaming \nchild`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['luck'].id,
    name: `an \nindie film \ngod`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['wit'].id,
    name: `the \ncantankerous \ncreator of \nthe perfect \ncomeback`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['lust'].id,
    name: `miss \nbulba \nsmellons`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['luck'].id,
    name: `a \nfortune-cookie \nfortune-teller`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['curiosity'].id,
    name: `any \ngiven \nmonkey`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['greed'].id,
    name: `your \nlovable \naccountant`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['creativity'].id,
    name: `a truly \noriginal elvis \nimpersonator`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['logic'].id,
    name: `the \nneologician`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['logic'].id,
    name: `a generic \nscientist`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['stealth'].id,
    name: `an honorary \nmember of the \nnew knights \ntemplar`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['luck'].id,
    name: `the \nlost miner`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['command'].id,
    name: `the charming, \nyoung host of \n"whose maze is \nthis anyway?"`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['faith'].id,
    name: `the tunnel \nvisionary`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['stealth'].id,
    name: `a \nmischievous \nmidget`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['wit'].id,
    name: `the life of \nthe party`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['philosophy'].id,
    name: `the \nepistemology \nprofessor \nat l.l.u.`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['charm'].id,
    name: `a \npaper-towel \nspokesman`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['luck'].id,
    name: `the mayor \n(by default)`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['stealth'].id,
    name: `a \nhit and run \nmuralist`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['know-how'].id,
    name: `the pasty \nwebmaster of \nnodebone.org`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['wit'].id,
    name: `the \nsinging \nscarecrow`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['stealth'].id,
    name: `a \ngoofy \nderelict`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['greed'].id,
    name: `the ceo \nof n.a.s.t.y. \n& sons`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['wit'].id,
    name: `the right-wing \ntour guide of \nthe leftward \nprovince`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['greed'].id,
    name: `a \ncross-dressing \nbanker`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['luck'].id,
    name: `a cat with \nthree more`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['philosophy'].id,
    name: `the \ndodecadent \naesthetic`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['logic'].id,
    name: `pioneer of the \nright-hand rule`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['greed'].id,
    name: `the \noft-begrudged \nmechanic`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['gusto'].id,
    name: `a \nflamboyant \nlotion \nsalesperson`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['stealth'].id,
    name: `a \nmanipulative \nsocialite`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['lust'].id,
    name: `a \ndelightful \ndominatrix`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['gusto'].id,
    name: `the \nwayward \nplaneswalker`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['philosophy'].id,
    name: `a \nconfounded \ncosmologist`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['wit'].id,
    name: `everyone's \nfavorite \nuncle`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['wit'].id,
    name: `an overly \npolite rapper`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['greed'].id,
    name: `a positive \nenergy bogart`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['gusto'].id,
    name: `the \nadventure \ncapitalist`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['luck'].id,
    name: `smiley, the \nleprechaun`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['lust'].id,
    name: `a feisty \nmarriage \ncounselor`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['logic'].id,
    name: `brawntown's \nbrackish vice-\ncomptroller`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['greed'].id,
    name: `a stealer \nof candy \nfrom babies`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['logic'].id,
    name: `the fallacy \nexpert at \nmazeman \nindustries`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['logic'].id,
    name: `a particular \nkind of \npathologist`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['luck'].id,
    name: `an \nunaccountably \nmorose game \ntheorist`,
  }, {
    canon: true,
    power_1_id: powers['logic'].id,
    power_2_id: powers['lust'].id,
    name: `a stranger \nwith candy`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['gusto'].id,
    name: `a \nmoustache-\ntwiddling \nvillain`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['philosophy'].id,
    name: `an \neccentric \nvigilante with \nan eye for \nthe greater \ngood`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['know-how'].id,
    name: `a \nlegally-blind \nprophet`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['lust'].id,
    name: `the \nbragging \nadulterer`,
  }, {
    canon: true,
    power_1_id: powers['philosophy'].id,
    power_2_id: powers['stealth'].id,
    name: `a stealthy \nphilosopher`,
  }, {
    canon: true,
    power_1_id: powers['philosophy'].id,
    power_2_id: powers['wit'].id,
    name: `an \nincorrigibly \nverbose \nsophist`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['wit'].id,
    name: `a \nwise-cracking \ncarpenter`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['logic'].id,
    name: `a \nfrustratingly \nconvincing \nfriend`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['lust'].id,
    name: `don wannabe, \nthe \nnot-so-chaste`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['gusto'].id,
    name: `an assistant \nscout master \nof the junior \nmaze explorers`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['luck'].id,
    name: `a \nbullet-dodging \ndesperado`,
  }, {
    canon: true,
    power_1_id: powers['greed'].id,
    power_2_id: powers['stealth'].id,
    name: `secretly, \nthe richest \nwoman in \nold mazonia`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['creativity'].id,
    name: `the \nofficial sculptor \nlaureate \nof mazeton, \nnew mazeland`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['luck'].id,
    name: `heir to the \nthrone of \nlabyritonon-\nstantonopolis`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['stealth'].id,
    name: `an old-school \npuppet master`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['greed'].id,
    name: `a \nseasoned \ntreasure-\nhunter`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['philosophy'].id,
    name: `someone \nelse's \nconscience`,
  }, {
    canon: true,
    power_1_id: powers['lust'].id,
    power_2_id: powers['stealth'].id,
    name: `a \nkiss-stealing \nsecond grader`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['curiosity'].id,
    name: `rocko, \nbouncer with \na dream`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['faith'].id,
    name: `the \nwitch-burning \ncrusader`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['wit'].id,
    name: `a church-\nbasement \ncheerleader`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['stealth'].id,
    name: `theseus \npaparazzo`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['lust'].id,
    name: `the \nbackstage \nbuttress`,
  }, {
    canon: true,
    power_1_id: powers['stealth'].id,
    power_2_id: powers['wit'].id,
    name: `just another \nsarcastic jerk`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['deviance'].id,
    name: `a shadow \ngovernment \nstrong-arm`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['faith'].id,
    name: `a \nmutton-\nchopped \nreverend`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['logic'].id,
    name: `the stoic \ncaptain that \nwould send \nyou to your \ndeath`,
  }, {
    canon: true,
    power_1_id: powers['faith'].id,
    power_2_id: powers['gusto'].id,
    name: `a pacifist \nconquistador`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['luck'].id,
    name: `seamus, the \nshamelessly \nswaggering \nswashbuckler`,
  }, {
    canon: true,
    power_1_id: powers['luck'].id,
    power_2_id: powers['wit'].id,
    name: `the \nred-handed \ntrickster with \na sheepish \ngrin`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['faith'].id,
    name: `the \nmaze pope`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['deviance'].id,
    name: `the \nsued bard`,
  }, {
    canon: true,
    power_1_id: powers['creativity'].id,
    power_2_id: powers['gusto'].id,
    name: `one of those \nemotional \nart teachers`,
  }, {
    canon: true,
    power_1_id: powers['curiosity'].id,
    power_2_id: powers['lust'].id,
    name: `a \nsentient \ncan of \nwhipped \ncream`,
  }, {
    canon: true,
    power_1_id: powers['gusto'].id,
    power_2_id: powers['logic'].id,
    name: `one really \ndetermined \nmailman`,
  }, {
    canon: true,
    power_1_id: powers['know-how'].id,
    power_2_id: powers['philosophy'].id,
    name: `the creator \nof \nlabyrinth life`,
  }, {
    canon: true,
    power_1_id: powers['brawn'].id,
    power_2_id: powers['gusto'].id,
    name: `minotaur \njackson`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['know-how'].id,
    name: `the plumber \nprom-queen`,
  }, {
    canon: true,
    power_1_id: powers['charm'].id,
    power_2_id: powers['philosophy'].id,
    name: `the \ndiscontiguous \npopularist of \ncritical maze \ntheory`,
  }, {
    canon: true,
    power_1_id: powers['command'].id,
    power_2_id: powers['curiosity'].id,
    name: `founder \nof the marcos \nand seeker \nof the polos`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['faith'].id,
    name: `the \nasinine \nfutilitarian`,
  }, {
    canon: true,
    power_1_id: powers['deviance'].id,
    power_2_id: powers['logic'].id,
    name: `the renegade \nrobot with a \nmaster plan`,
  }].map((raw): GameRoleInsert => {
    if (raw.power_1_id > raw.power_2_id) {
      [raw.power_1_id, raw.power_2_id] = [raw.power_2_id, raw.power_1_id];
    }

    return raw;
  });
};
