#include "mpc_plugin.h"
extern "C" {
void* orb_engine_create();
int orb_engine_process(void*, const float* const*, float**, int);
}
class OpenRB338MPC : public mpc::Plugin {
public:
    static mpc::PluginInfo makeInfo() {
        mpc::PluginInfo info;
        info.name = "OpenRB 338";
        info.vendor = "ReKlone";
        info.uniqueId = MPC_FOURCC('O','r','b','3');
        info.version = 1000;
        info.isInstrument = true;
        info.numInputs = 0;
        info.numOutputs = 2;
        return info;
    }
    OpenRB338MPC() : mpc::Plugin(makeInfo()) { engine_ = orb_engine_create(); }
    void process(mpc::ProcessContext& ctx) override {
        if (!engine_ || ctx.numOutputs < 1 || ctx.numFrames <= 0) return;
        float* outL = *(ctx.outputs + 0);
        float* outR = ctx.numOutputs > 1 ? *(ctx.outputs + 1) : outL;
        float* outs[2] = { outL, outR };
        orb_engine_process(engine_, nullptr, outs, ctx.numFrames);
    }
private:
    void* engine_ = nullptr;
};
MPC_PLUGIN_ENTRY(OpenRB338MPC)
