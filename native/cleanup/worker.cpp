// One private stdin request per process. Never put transcript text in argv.
#include <llama.h>
#include <iostream>
#include <iterator>
#include <string>
#include <vector>

int main(int argc, char **argv) {
    if (argc != 3) return 1;
    std::string input(std::istreambuf_iterator<char>(std::cin), {});
    const bool meeting = std::string(argv[2]) == "meeting";
    const int budget = meeting ? 2048 : 512;
    if (input.empty() || input.size() > (meeting ? 14000 : 768)) return 1;
    auto prompt = meeting ? input : std::string(argv[2]) == "legacy"
        ? "<|user|>\n" + input + "<|im_end|>\n<|assistant|>\n"
        : "<|im_start|>user\n" + input + "<|im_end|>\n<|im_start|>assistant\n";
    if (std::string(argv[2]) == "chatml-retry") prompt += "<think>\n\n</think>\n\n";
    llama_backend_init();
    auto params = llama_model_default_params();
    params.n_gpu_layers = 0;
    auto *model = llama_model_load_from_file(argv[1], params);
    if (!model) return 2;
    auto *vocab = llama_model_get_vocab(model);
    std::vector<llama_token> tokens(meeting ? 14336 : 1024);
    int n = llama_tokenize(vocab, prompt.data(), prompt.size(), tokens.data(), tokens.size(), true, true);
    if (n <= 0) return 4;
    // Allow the entire prompt plus the generation budget.
    auto cp = llama_context_default_params();
    cp.n_ctx = ((n + budget + 255) / 256) * 256;
    cp.n_batch = n < 32 ? 32 : n;
    cp.n_ubatch = cp.n_batch < 256 ? cp.n_batch : 256;
    auto *ctx = llama_init_from_model(model, cp);
    if (!ctx) return 3;
    auto *sampler = llama_sampler_init_greedy();
    auto batch = llama_batch_get_one(tokens.data(), n);
    std::string output;
    int status = 5;
    llama_token token;
    for (int step = 0; step < budget; ++step) {
        if (llama_decode(ctx, batch) != 0) break;
        token = llama_sampler_sample(sampler, ctx, -1);
        if (llama_vocab_is_eog(vocab, token)) {
            status = 0;
            break;
        }
        char piece[512];
        int len = llama_token_to_piece(vocab, token, piece, sizeof(piece), 0, true);
        if (len <= 0) break;
        output.append(piece, len);
        if (output.size() > (meeting ? 65536 : 3072)) break;
        batch = llama_batch_get_one(&token, 1);
    }
    if (!status) std::cout << output;
    llama_sampler_free(sampler);
    llama_free(ctx);
    llama_model_free(model);
    llama_backend_free();
    return status;
}
