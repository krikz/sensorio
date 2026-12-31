//
// Вывод под присмотром: пишет в журнал, когда он поднялся и опустился, по часам эмулятора.
//
using Antmicro.Renode.Core;
using Antmicro.Renode.Logging;
using Antmicro.Renode.Peripherals;

namespace Antmicro.Renode.Peripherals.Miscellaneous
{
    public class Watched : IPeripheral, IGPIOReceiver
    {
        public Watched(IMachine machine)
        {
            this.machine = machine;
        }

        public void Reset()
        {
        }

        public void OnGPIO(int number, bool value)
        {
            if(value != level)
            {
                level = value;
                this.Log(LogLevel.Info, "{0} на {1:F4} с", value ? "поднялся" : "опустился", machine.ElapsedVirtualTime.TimeElapsed.TotalSeconds);
            }
        }

        private readonly IMachine machine;
        private bool level;
    }
}
