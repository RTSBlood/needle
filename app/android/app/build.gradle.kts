import java.util.Properties
import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    id("com.android.application")
}

// ABIs shipped in the single release APK. Debug builds add x86_64 for the emulator.
// Override with e.g. -Pneedle.abis=x86_64 (quick emulator iterations) or
// -Pneedle.abis=arm64-v8a,armeabi-v7a (32-bit ARM too). Skia has no prebuilt binaries for
// armeabi-v7a: that ABI needs Skia built from source (clang, ninja and python on a Linux host).
val releaseAbis = listOf("arm64-v8a")
val debugAbis = releaseAbis + "x86_64"
val abiOverride: List<String>? =
    providers.gradleProperty("needle.abis").orNull?.split(',')?.map(String::trim)

// Release signing secrets: environment variables first, then an untracked keystore.properties.
val keystoreProperties = Properties().apply {
    val file = rootProject.file("keystore.properties")
    if (file.isFile) file.inputStream().use { load(it) }
}

fun secret(name: String): String? =
    providers.environmentVariable(name).orNull ?: keystoreProperties.getProperty(name)

android {
    namespace = "org.needle.speedometer"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    ndkVersion = "30.0.16248370"

    // No Kotlin in this project: drop AGP's built-in Kotlin and its implicit standard library.
    enableKotlin = false

    defaultConfig {
        applicationId = "org.needle.speedometer"
        minSdk = 24
        targetSdk = 36
        versionCode = 5
        versionName = "0.1.4"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    flavorDimensions += "network"
    productFlavors {
        // Declares android.permission.INTERNET for the optional data downloads.
        create("full") {
            dimension = "network"
        }
        // No INTERNET permission at all: downloads are impossible.
        create("offline") {
            dimension = "network"
            applicationIdSuffix = ".offline"
        }
    }

    signingConfigs {
        create("release") {
            val storePath = secret("NEEDLE_KEYSTORE_FILE")
            if (storePath != null) {
                storeFile = file(storePath)
                storePassword = secret("NEEDLE_KEYSTORE_PASSWORD")
                keyAlias = secret("NEEDLE_KEY_ALIAS")
                keyPassword = secret("NEEDLE_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Without a configured keystore the build produces an unsigned APK.
            signingConfig = signingConfigs.getByName("release").takeIf { it.storeFile != null }
            vcsInfo {
                include = false
            }
        }
    }

    // No opaque dependency blob in the APK signing block or the bundle.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    packaging {
        jniLibs {
            // Libraries are stored uncompressed and page-aligned, mapped straight from the APK.
            useLegacyPackaging = false
        }
    }
}

/** Builds the Rust library for a set of ABIs with cargo-ndk and lays it out as a jniLibs tree. */
abstract class CargoNdkBuild @Inject constructor(
    private val execOperations: ExecOperations,
    private val fileSystemOperations: FileSystemOperations,
) : DefaultTask() {
    @get:Internal
    abstract val crateDirectory: DirectoryProperty

    @get:Internal
    abstract val sdkDirectory: DirectoryProperty

    @get:Internal
    abstract val ndkDirectory: DirectoryProperty

    @get:Input
    abstract val abis: ListProperty<String>

    @get:Input
    abstract val minApiLevel: Property<Int>

    @get:Input
    abstract val compileApiLevel: Property<Int>

    @get:Input
    abstract val buildTools: Property<String>

    @get:Input
    abstract val releaseProfile: Property<Boolean>

    /** Whether the library contains the code that downloads offline data. */
    @get:Input
    abstract val network: Property<Boolean>

    /** Whether Skia is compiled from its sources instead of downloaded ready-made. */
    @get:Input
    abstract val skiaFromSource: Property<Boolean>

    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    init {
        // Cargo does its own (cheap) up-to-date check; always ask it.
        outputs.upToDateWhen { false }
    }

    @TaskAction
    fun build() {
        // Start from an empty tree so that a removed ABI does not linger.
        fileSystemOperations.delete { delete(outputDirectory) }
        val sdk = sdkDirectory.get().asFile
        val cargoBin = File(System.getProperty("user.home"), ".cargo/bin").absolutePath
        val arguments = buildList {
            add("cargo")
            add("ndk")
            abis.get().forEach {
                add("--target")
                add(it)
            }
            add("--platform")
            add(minApiLevel.get().toString())
            add("--output-dir")
            add(outputDirectory.get().asFile.absolutePath)
            add("build")
            add("--locked")
            add("--package")
            add("needle-app")
            add("--lib")
            if (releaseProfile.get()) add("--release")
            // The offline flavour is built without any networking code.
            if (!network.get()) add("--no-default-features")
        }
        // Without ".." in it: the same spelling as the paths the compiler sees.
        val crate = crateDirectory.get().asFile.canonicalFile
        // The workspace holds the crate and the directory of everything cargo generates.
        val workspace = crate.parentFile
        val cargoHome = System.getenv("CARGO_HOME") ?: File(System.getProperty("user.home"), ".cargo").absolutePath
        val releaseFlags = listOf(
            // A panic aborts, so nothing ever unwinds: the unwinding tables are dead weight.
            "-C", "force-unwind-tables=no",
            // Identical functions are stored once.
            "-C", "link-arg=-Wl,--icf=all",
            // Relocations are stored packed; Android reads them since version 6.
            "-C", "link-arg=-Wl,--pack-dyn-relocs=android",
            // The library must not carry the paths of the machine that built it: they name its
            // user, and they would make two builds of the same sources differ.
            "--remap-path-prefix=$cargoHome=/cargo",
            "--remap-path-prefix=${workspace.absolutePath}=/needle",
        )
        execOperations.exec {
            workingDir = crate
            if (releaseProfile.get()) {
                // Separated by the unit separator, so that paths may contain spaces.
                environment("CARGO_ENCODED_RUSTFLAGS", releaseFlags.joinToString("\u001f"))
            }
            environment("PATH", cargoBin + File.pathSeparator + System.getenv("PATH"))
            environment("ANDROID_HOME", sdk.absolutePath)
            environment("ANDROID_NDK_HOME", ndkDirectory.get().asFile.absolutePath)
            // Read by the Skia build when it compiles from source.
            environment("ANDROID_NDK", ndkDirectory.get().asFile.absolutePath)
            if (skiaFromSource.get()) environment("FORCE_SKIA_BUILD", "1")
            // Slint compiles a small Java helper during the Rust build.
            environment("ANDROID_JAR", File(sdk, "platforms/android-${compileApiLevel.get()}/android.jar").absolutePath)
            environment("ANDROID_BUILD_TOOLS_VERSION", buildTools.get())
            environment("JAVA_HOME", System.getProperty("java.home"))
            commandLine(arguments)
        }
    }
}

androidComponents {
    onVariants { variant ->
        val isRelease = variant.buildType == "release"
        val variantName = variant.name.replaceFirstChar(Char::uppercase)
        val cargoTask = tasks.register<CargoNdkBuild>("cargoNdk$variantName") {
            group = "build"
            description = "Builds the Rust library for the ${variant.name} variant."
            crateDirectory.set(rootProject.layout.projectDirectory.dir(".."))
            sdkDirectory.set(androidComponents.sdkComponents.sdkDirectory)
            ndkDirectory.set(androidComponents.sdkComponents.ndkDirectory)
            abis.set(abiOverride ?: if (isRelease) releaseAbis else debugAbis)
            minApiLevel.set(variant.minSdk.apiLevel)
            compileApiLevel.set(android.compileSdk)
            buildTools.set(android.buildToolsVersion)
            releaseProfile.set(isRelease)
            network.set(variant.flavorName != "offline")
            // -Pneedle.skiaFromSource=true, for builders that accept no ready-made binaries.
            skiaFromSource.set(providers.gradleProperty("needle.skiaFromSource").map { it.toBoolean() }.orElse(false))
        }
        // Registers the task output as a jniLibs source directory of this variant; AGP wires the
        // task dependency for the merge step by itself.
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoTask, CargoNdkBuild::outputDirectory)
    }
}
