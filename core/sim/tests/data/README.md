# Настоящие спуски

## На доске

`slalom-pro.csv` и `slalom-amateur.csv` — два спуска параллельного слалома-гиганта: профи Кубка мира и опытный любитель, без имён. Углы тела измерены
датчиками на 128 Гц, здесь они прорежены до десяти строк в секунду; в начале — повороты: сторона, начало и конец, с.

Откуда: [snowboard-imu-kinematics](https://github.com/AndreaFerroni/snowboard-imu-kinematics), открытый пример `docs/assets/mannequin_demo_3d.html`.
Пересчитано: голень — наклон доски, к носкам плюс; колено — от прямой ноги, датчик был на передней; таз и спина — от отвеса.

MIT License. Copyright (c) 2026 Andrea Ferroni

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE. 

## На лыжах

`ski-instructors.csv` — восемь видов поворотов австрийской школы: плуг (SP), из плуга в параллель (SPP), параллельные длинные и короткие (BPL, BPS), они же
быстрые (APL, APS), резаные длинные (CL) и короткие эксперта (ES). Двенадцать инструкторов, восемь камер на склоне, средние по всем. Перед каждым видом —
сколько длится поворот, с, скорость, м/с, радиус, м, и уклон, °; дальше раз в десятую долю поворота — углы внутренней и внешней ноги, спины, канты и где
центр тяжести.

Откуда: M. Zwölfer, G. C. Cuniberti, W. Nachbauer, «Quantification of Kinematic Characteristics Across Alpine Skiing Turn Types Using Automated Outdoor
Motion Capture», 2026, [doi:10.21203/rs.3.rs-10961651/v1](https://doi.org/10.21203/rs.3.rs-10961651/v1), препринт,
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Числа сняты с рисунков 2, 3, 5 и 6: таблиц в статье нет, поэтому они верны до градуса-двух.
