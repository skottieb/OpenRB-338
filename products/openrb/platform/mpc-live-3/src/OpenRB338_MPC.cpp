#include "mpc_plugin.h"
#include "/Users/skottieb/ReKlone/repos/ReKlone/sdk/sqzd/adapters/mpc/SqzdMpcPlugin.h"
#include "/Users/skottieb/ReKlone/repos/ReKlone/sdk/sqzd/processors/OpenRB338Processor.h"
class OpenRB338MPC : public sqzd::SqzdMpcPlugin {
public:
    static mpc::PluginInfo makeInfo() {
        return { 'Orb3', "OpenRB 338", "ReKlone", mpc::PluginType::Instrument, 0, 2 };
    }
    OpenRB338MPC() : sqzd::SqzdMpcPlugin(makeInfo(), std::make_unique<sqzd::OpenRB338Processor>()) {}
};
MPC_PLUGIN_ENTRY(OpenRB338MPC)