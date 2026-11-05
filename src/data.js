// Демонстрационные данные. Позже будут приходить с сервера.

window.RARITIES = {
  common: { name: 'Обычный', order: 0 },
  rare: { name: 'Редкий', order: 1 },
  epic: { name: 'Эпический', order: 2 },
  legendary: { name: 'Легендарный', order: 3 },
};

window.CATEGORIES = {
  beast: 'Звери',
  machine: 'Механизмы',
  spirit: 'Потустороннее',
};

window.COSMETICS = [
  { id: 'raven', name: 'Ворон', category: 'beast', rarity: 'rare', text: 'Сидит на плече и громко каркает, когда рядом кто-то крадётся.' },
  { id: 'vampirebat', name: 'Летучая мышь-вампир', category: 'beast', rarity: 'legendary', text: 'Награда за ночь кровавой луны. Днём прячется под плащом.' },
  { id: 'bonerat', name: 'Костяная крыса', category: 'spirit', rarity: 'epic', text: 'От крысы остались одни кости, но привычки никуда не делись.' },
  { id: 'altaracolyte', name: 'Аколит алтаря', category: 'spirit', rarity: 'legendary', text: 'Маленький служитель забытого культа. Молится за вас без перерыва.' },
  { id: 'ashmoth', name: 'Пепельная моль', category: 'spirit', rarity: 'epic', text: 'Оставляет за собой след тлеющего пепла. Только до конца октября.' },
  { id: 'embersprite', name: 'Искорка', category: 'spirit', rarity: 'rare', text: 'Дух углей из кузницы. Тёплая, но обнимать не советуем.' },
  { id: 'riftmote', name: 'Частица разлома', category: 'spirit', rarity: 'epic', text: 'Осколок чужого мира, который решил, что вы ему нравитесь.' },
  { id: 'wanderer', name: 'Странник', category: 'spirit', rarity: 'legendary', text: 'Никто не знает, откуда он пришёл. Он тоже.' },
  { id: 'censer', name: 'Кадило', category: 'spirit', rarity: 'rare', text: 'Парящее кадило, разгоняющее туман сладким дымом.' },
  { id: 'clockworkspider', name: 'Заводной паук', category: 'machine', rarity: 'epic', text: 'Тикает, щёлкает и иногда плетёт медную паутину.' },
  { id: 'owlautomaton', name: 'Механическая сова', category: 'machine', rarity: 'epic', text: 'Поворачивает голову на все 360 градусов и ничего не забывает.' },
  { id: 'robocat', name: 'Робокот', category: 'machine', rarity: 'rare', text: 'Мурлычет на частоте работающего двигателя.' },
  { id: 'technodog', name: 'Технопёс', category: 'machine', rarity: 'rare', text: 'Верный, как обычный пёс, но не линяет.' },
  { id: 'cat', name: 'Кот', category: 'beast', rarity: 'common', text: 'Обычный кот. Приходит, когда сам захочет.' },
  { id: 'rat', name: 'Крыса', category: 'beast', rarity: 'common', text: 'Знает все ходы в подвалах Пристани.' },
  { id: 'dormouse', name: 'Соня', category: 'beast', rarity: 'common', text: 'Спит при любой возможности, даже в бою.' },
  { id: 'hamster', name: 'Хомяк', category: 'beast', rarity: 'common', text: 'Набивает щёки всем, что плохо лежит.' },
  { id: 'frog', name: 'Лягушка', category: 'beast', rarity: 'common', text: 'Болотная лягушка. Квакает к дождю.' },
  { id: 'firefly', name: 'Светлячок', category: 'beast', rarity: 'rare', text: 'Слабо освещает дорогу в тёмных лесах.' },
  { id: 'chibimoth', name: 'Мотылёк-малыш', category: 'beast', rarity: 'rare', text: 'Крохотный мотылёк, который всегда летит к ближайшему факелу.' },
  { id: 'mushroom', name: 'Грибочек', category: 'beast', rarity: 'common', text: 'Ходячий гриб. Съедобность не проверялась.' },
  { id: 'nut', name: 'Орешек', category: 'beast', rarity: 'common', text: 'Живой жёлудь с очень серьёзным выражением лица.' },
  { id: 'slime', name: 'Слизень', category: 'spirit', rarity: 'rare', text: 'Липкий, дрожащий и бесконечно преданный.' },
];
