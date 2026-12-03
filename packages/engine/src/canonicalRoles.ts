import type { PowerName } from './types';

export type CanonicalRoleDef = {
  readonly power1: PowerName;
  readonly power2: PowerName;
  readonly name: string;
};

export const CANONICAL_ROLES: readonly CanonicalRoleDef[] = [
  {
    power1: 'brawn',
    power2: 'command',
    name: 'the hallball \nteam captain',
  },
  {
    power1: 'brawn',
    power2: 'philosophy',
    name: 'that pesky \nsocial \ndarwinist',
  },
  {
    power1: 'creativity',
    power2: 'philosophy',
    name: 'an optimistic \nomniversalist',
  },
  {
    power1: 'curiosity',
    power2: 'faith',
    name: 'a trapped \nsolipsist',
  },
  {
    power1: 'curiosity',
    power2: 'know-how',
    name: 'the \nhousewife-\nturned-\nalchemist',
  },
  {
    power1: 'faith',
    power2: 'luck',
    name: 'a cellphone \ncyclist',
  },
  {
    power1: 'brawn',
    power2: 'know-how',
    name: 'the \nbombastic \nbassoonist of \nthe branching \nbrass band',
  },
  {
    power1: 'command',
    power2: 'deviance',
    name: 'the \nself-righteous \nemperor of \nthe western \nquadrangle',
  },
  {
    power1: 'curiosity',
    power2: 'wit',
    name: 'an \nesoteric \ncharacter',
  },
  {
    power1: 'greed',
    power2: 'know-how',
    name: 'a miserly \nentrepreneur',
  },
  {
    power1: 'greed',
    power2: 'lust',
    name: "daddy's \nlittle girl",
  },
  {
    power1: 'know-how',
    power2: 'wit',
    name: 'the original \nscreenwriter of \n"three men \nand a lab rat"',
  },
  {
    power1: 'charm',
    power2: 'creativity',
    name: 'the beloved \nauthor of \n"gingerbread \nhallways"',
  },
  {
    power1: 'deviance',
    power2: 'stealth',
    name: 'a \ncleaning \nlady with \nsomething \nto hide',
  },
  {
    power1: 'greed',
    power2: 'philosophy',
    name: 'a seminar \nconductor',
  },
  {
    power1: 'gusto',
    power2: 'know-how',
    name: 'a \njack of all \ntrades',
  },
  {
    power1: 'know-how',
    power2: 'stealth',
    name: 'the \nsecret \ngardener',
  },
  {
    power1: 'lust',
    power2: 'philosophy',
    name: 'jeff, the \nhedonist',
  },
  {
    power1: 'command',
    power2: 'know-how',
    name: 'an \nunharnessed \nhypnotist',
  },
  {
    power1: 'curiosity',
    power2: 'deviance',
    name: 'an acolyte \nof the \nexit-seekers \nsociety',
  },
  {
    power1: 'faith',
    power2: 'philosophy',
    name: 'the \nhermit',
  },
  {
    power1: 'greed',
    power2: 'wit',
    name: 'a \npyramid \nschemer',
  },
  {
    power1: 'logic',
    power2: 'stealth',
    name: 'one \nlonely \nlab rat',
  },
  {
    power1: 'lust',
    power2: 'wit',
    name: 'manny, the \nsweet-talking \nbarfly',
  },
  {
    power1: 'brawn',
    power2: 'lust',
    name: 'the last \nmysogynist \nstanding',
  },
  {
    power1: 'brawn',
    power2: 'stealth',
    name: "someone \nyou don't \nwant to \nmess with",
  },
  {
    power1: 'charm',
    power2: 'deviance',
    name: 'the oddly \nromantic \nproprietor \nof the local \nvomitarium',
  },
  {
    power1: 'creativity',
    power2: 'know-how',
    name: 'a landscape \nphotographer',
  },
  {
    power1: 'creativity',
    power2: 'lust',
    name: 'an \namorous \nanime \nanimator',
  },
  {
    power1: 'faith',
    power2: 'lust',
    name: 'a sexy \nlesbian \nwiccan',
  },
  {
    power1: 'command',
    power2: 'philosophy',
    name: 'a \nsocial \ncatalyst',
  },
  {
    power1: 'creativity',
    power2: 'curiosity',
    name: 'the \ndreaming \nchild',
  },
  {
    power1: 'creativity',
    power2: 'luck',
    name: 'an \nindie film \ngod',
  },
  {
    power1: 'creativity',
    power2: 'wit',
    name: 'the \ncantankerous \ncreator of \nthe perfect \ncomeback',
  },
  {
    power1: 'deviance',
    power2: 'lust',
    name: 'miss \nbulba \nsmellons',
  },
  {
    power1: 'know-how',
    power2: 'luck',
    name: 'a \nfortune-cookie \nfortune-teller',
  },
  {
    power1: 'charm',
    power2: 'curiosity',
    name: 'any \ngiven \nmonkey',
  },
  {
    power1: 'charm',
    power2: 'greed',
    name: 'your \nlovable \naccountant',
  },
  {
    power1: 'command',
    power2: 'creativity',
    name: 'a truly \noriginal elvis \nimpersonator',
  },
  {
    power1: 'creativity',
    power2: 'logic',
    name: 'the \nneologician',
  },
  {
    power1: 'curiosity',
    power2: 'logic',
    name: 'a generic \nscientist',
  },
  {
    power1: 'faith',
    power2: 'stealth',
    name: 'an honorary \nmember of the \nnew knights \ntemplar',
  },
  {
    power1: 'brawn',
    power2: 'luck',
    name: 'the \nlost miner',
  },
  {
    power1: 'charm',
    power2: 'command',
    name: 'the charming, \nyoung host of \n"whose maze is \nthis anyway?"',
  },
  {
    power1: 'creativity',
    power2: 'faith',
    name: 'the tunnel \nvisionary',
  },
  {
    power1: 'curiosity',
    power2: 'stealth',
    name: 'a \nmischievous \nmidget',
  },
  {
    power1: 'gusto',
    power2: 'wit',
    name: 'the life of \nthe party',
  },
  {
    power1: 'logic',
    power2: 'philosophy',
    name: 'the \nepistemology \nprofessor \nat l.l.u.',
  },
  {
    power1: 'brawn',
    power2: 'charm',
    name: 'a \npaper-towel \nspokesman',
  },
  {
    power1: 'charm',
    power2: 'luck',
    name: 'the mayor \n(by default)',
  },
  {
    power1: 'creativity',
    power2: 'stealth',
    name: 'a \nhit and run \nmuralist',
  },
  {
    power1: 'deviance',
    power2: 'know-how',
    name: 'the pasty \nwebmaster of \nnodebone.org',
  },
  {
    power1: 'logic',
    power2: 'wit',
    name: 'the \nsinging \nscarecrow',
  },
  {
    power1: 'luck',
    power2: 'stealth',
    name: 'a \ngoofy \nderelict',
  },
  {
    power1: 'command',
    power2: 'greed',
    name: 'the ceo \nof n.a.s.t.y. \n& sons',
  },
  {
    power1: 'command',
    power2: 'wit',
    name: 'the right-wing \ntour guide of \nthe leftward \nprovince',
  },
  {
    power1: 'curiosity',
    power2: 'greed',
    name: 'a \ncross-dressing \nbanker',
  },
  {
    power1: 'curiosity',
    power2: 'luck',
    name: 'a cat with \nthree more',
  },
  {
    power1: 'curiosity',
    power2: 'philosophy',
    name: 'the \ndodecadent \naesthetic',
  },
  {
    power1: 'faith',
    power2: 'logic',
    name: 'pioneer of the \nright-hand rule',
  },
  {
    power1: 'brawn',
    power2: 'greed',
    name: 'the \noft-begrudged \nmechanic',
  },
  {
    power1: 'charm',
    power2: 'gusto',
    name: 'a \nflamboyant \nlotion \nsalesperson',
  },
  {
    power1: 'charm',
    power2: 'stealth',
    name: 'a \nmanipulative \nsocialite',
  },
  {
    power1: 'command',
    power2: 'lust',
    name: 'a \ndelightful \ndominatrix',
  },
  {
    power1: 'curiosity',
    power2: 'gusto',
    name: 'the \nwayward \nplaneswalker',
  },
  {
    power1: 'luck',
    power2: 'philosophy',
    name: 'a \nconfounded \ncosmologist',
  },
  {
    power1: 'charm',
    power2: 'wit',
    name: "everyone's \nfavorite \nuncle",
  },
  {
    power1: 'deviance',
    power2: 'wit',
    name: 'an overly \npolite rapper',
  },
  {
    power1: 'faith',
    power2: 'greed',
    name: 'a positive \nenergy bogart',
  },
  {
    power1: 'greed',
    power2: 'gusto',
    name: 'the \nadventure \ncapitalist',
  },
  {
    power1: 'greed',
    power2: 'luck',
    name: 'smiley, the \nleprechaun',
  },
  {
    power1: 'know-how',
    power2: 'lust',
    name: 'a feisty \nmarriage \ncounselor',
  },
  {
    power1: 'brawn',
    power2: 'logic',
    name: "brawntown's \nbrackish vice-\ncomptroller",
  },
  {
    power1: 'deviance',
    power2: 'greed',
    name: 'a stealer \nof candy \nfrom babies',
  },
  {
    power1: 'greed',
    power2: 'logic',
    name: 'the fallacy \nexpert at \nmazeman \nindustries',
  },
  {
    power1: 'know-how',
    power2: 'logic',
    name: 'a particular \nkind of \npathologist',
  },
  {
    power1: 'logic',
    power2: 'luck',
    name: 'an \nunaccountably \nmorose game \ntheorist',
  },
  {
    power1: 'logic',
    power2: 'lust',
    name: 'a stranger \nwith candy',
  },
  {
    power1: 'deviance',
    power2: 'gusto',
    name: 'a \nmoustache-\ntwiddling \nvillain',
  },
  {
    power1: 'deviance',
    power2: 'philosophy',
    name: 'an \neccentric \nvigilante with \nan eye for \nthe greater \ngood',
  },
  {
    power1: 'faith',
    power2: 'know-how',
    name: 'a \nlegally-blind \nprophet',
  },
  {
    power1: 'gusto',
    power2: 'lust',
    name: 'the \nbragging \nadulterer',
  },
  {
    power1: 'philosophy',
    power2: 'stealth',
    name: 'a stealthy \nphilosopher',
  },
  {
    power1: 'philosophy',
    power2: 'wit',
    name: 'an \nincorrigibly \nverbose \nsophist',
  },
  {
    power1: 'brawn',
    power2: 'wit',
    name: 'a \nwise-cracking \ncarpenter',
  },
  {
    power1: 'charm',
    power2: 'logic',
    name: 'a \nfrustratingly \nconvincing \nfriend',
  },
  {
    power1: 'charm',
    power2: 'lust',
    name: 'don wannabe, \nthe \nnot-so-chaste',
  },
  {
    power1: 'command',
    power2: 'gusto',
    name: 'an assistant \nscout master \nof the junior \nmaze explorers',
  },
  {
    power1: 'deviance',
    power2: 'luck',
    name: 'a \nbullet-dodging \ndesperado',
  },
  {
    power1: 'greed',
    power2: 'stealth',
    name: 'secretly, \nthe richest \nwoman in \nold mazonia',
  },
  {
    power1: 'brawn',
    power2: 'creativity',
    name: 'the \nofficial sculptor \nlaureate \nof mazeton, \nnew mazeland',
  },
  {
    power1: 'command',
    power2: 'luck',
    name: 'heir to the \nthrone of \nlabyritonon-\nstantonopolis',
  },
  {
    power1: 'command',
    power2: 'stealth',
    name: 'an old-school \npuppet master',
  },
  {
    power1: 'creativity',
    power2: 'greed',
    name: 'a \nseasoned \ntreasure-\nhunter',
  },
  {
    power1: 'gusto',
    power2: 'philosophy',
    name: "someone \nelse's \nconscience",
  },
  {
    power1: 'lust',
    power2: 'stealth',
    name: 'a \nkiss-stealing \nsecond grader',
  },
  {
    power1: 'brawn',
    power2: 'curiosity',
    name: 'rocko, \nbouncer with \na dream',
  },
  {
    power1: 'brawn',
    power2: 'faith',
    name: 'the \nwitch-burning \ncrusader',
  },
  {
    power1: 'faith',
    power2: 'wit',
    name: 'a church-\nbasement \ncheerleader',
  },
  {
    power1: 'gusto',
    power2: 'stealth',
    name: 'theseus \npaparazzo',
  },
  {
    power1: 'luck',
    power2: 'lust',
    name: 'the \nbackstage \nbuttress',
  },
  {
    power1: 'stealth',
    power2: 'wit',
    name: 'just another \nsarcastic jerk',
  },
  {
    power1: 'brawn',
    power2: 'deviance',
    name: 'a shadow \ngovernment \nstrong-arm',
  },
  {
    power1: 'charm',
    power2: 'faith',
    name: 'a \nmutton-\nchopped \nreverend',
  },
  {
    power1: 'command',
    power2: 'logic',
    name: 'the stoic \ncaptain that \nwould send \nyou to your \ndeath',
  },
  {
    power1: 'faith',
    power2: 'gusto',
    name: 'a pacifist \nconquistador',
  },
  {
    power1: 'gusto',
    power2: 'luck',
    name: 'seamus, the \nshamelessly \nswaggering \nswashbuckler',
  },
  {
    power1: 'luck',
    power2: 'wit',
    name: 'the \nred-handed \ntrickster with \na sheepish \ngrin',
  },
  {
    power1: 'command',
    power2: 'faith',
    name: 'the \nmaze pope',
  },
  {
    power1: 'creativity',
    power2: 'deviance',
    name: 'the \nsued bard',
  },
  {
    power1: 'creativity',
    power2: 'gusto',
    name: 'one of those \nemotional \nart teachers',
  },
  {
    power1: 'curiosity',
    power2: 'lust',
    name: 'a \nsentient \ncan of \nwhipped \ncream',
  },
  {
    power1: 'gusto',
    power2: 'logic',
    name: 'one really \ndetermined \nmailman',
  },
  {
    power1: 'know-how',
    power2: 'philosophy',
    name: 'the creator \nof \nlabyrinth life',
  },
  {
    power1: 'brawn',
    power2: 'gusto',
    name: 'minotaur \njackson',
  },
  {
    power1: 'charm',
    power2: 'know-how',
    name: 'the plumber \nprom-queen',
  },
  {
    power1: 'charm',
    power2: 'philosophy',
    name: 'the \ndiscontiguous \npopularist of \ncritical maze \ntheory',
  },
  {
    power1: 'command',
    power2: 'curiosity',
    name: 'founder \nof the marcos \nand seeker \nof the polos',
  },
  {
    power1: 'deviance',
    power2: 'faith',
    name: 'the \nasinine \nfutilitarian',
  },
  {
    power1: 'deviance',
    power2: 'logic',
    name: 'the renegade \nrobot with a \nmaster plan',
  },
];
